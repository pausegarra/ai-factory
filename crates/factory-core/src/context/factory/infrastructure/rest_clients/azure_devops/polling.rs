use super::{boards, review, AzureDevOps, AzurePollRead, AzureReadRequest, AzureReadResponse};
use crate::{AzureRepositoryScope, AzureScanStamp, Factory, Result, SourceConnector, TriggerEvent};
use anyhow::{ensure, Context};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct AzurePollState {
    cursors: HashMap<(String, String, AzureRepositoryScope), Cursor>,
    next_scope: usize,
}

struct Cursor {
    stamp: AzureScanStamp,
    repository: Value,
    ids: Vec<u64>,
    next: usize,
    phase: Phase,
    candidates: Vec<TriggerEvent>,
    pending: Vec<crate::Run>,
    obsolete: Vec<crate::Run>,
}

enum Phase {
    Actor,
    Repository,
    Pages {
        skip: usize,
        seen: HashSet<u64>,
        pages: usize,
    },
    Detail,
    ForkRepository {
        pr: Value,
        scope: AzureRepositoryScope,
        reference: String,
    },
    Ref {
        pr: Value,
        scope: AzureRepositoryScope,
        reference: String,
        continuation: Option<String>,
        seen: HashSet<String>,
        matched: Option<String>,
    },
    BoardsPages {
        after: u64,
        pages: usize,
    },
    WorkItem,
    WorkStates {
        item: Value,
        kind: String,
    },
    Complete,
}

impl Cursor {
    fn new(stamp: AzureScanStamp, pending: Vec<crate::Run>) -> Self {
        Self {
            stamp,
            repository: Value::Null,
            ids: Vec::new(),
            next: 0,
            phase: Phase::Actor,
            candidates: Vec::new(),
            pending,
            obsolete: Vec::new(),
        }
    }

    fn request(&self, source: &SourceConnector) -> Option<AzureReadRequest> {
        let scope = &self.stamp.scope;
        Some(match &self.phase {
            Phase::Actor => AzureReadRequest::Actor,
            Phase::Repository => AzureReadRequest::Repository(scope.clone()),
            Phase::Pages { skip, .. } => {
                AzureReadRequest::PrPage(scope.clone(), source.account.clone(), *skip)
            }
            Phase::Detail => AzureReadRequest::Pr(scope.clone(), self.ids[self.next]),
            Phase::ForkRepository { scope, .. } => AzureReadRequest::Repository(scope.clone()),
            Phase::Ref {
                scope,
                reference,
                continuation,
                ..
            } => AzureReadRequest::RefPage(scope.clone(), reference.clone(), continuation.clone()),
            Phase::BoardsPages { after, .. } => AzureReadRequest::WiqlPage(scope.clone(), *after),
            Phase::WorkItem => AzureReadRequest::WorkItem(scope.clone(), self.ids[self.next]),
            Phase::WorkStates { kind, .. } => {
                AzureReadRequest::ItemStates(scope.clone(), kind.clone())
            }
            Phase::Complete => return None,
        })
    }

    fn advance(
        &mut self,
        source: &SourceConnector,
        response: AzureReadResponse,
        factory: &Factory,
    ) -> Result<()> {
        let scope = &self.stamp.scope;
        let body = response.body;
        match &mut self.phase {
            Phase::Actor => self.phase = Phase::Repository,
            Phase::Repository => {
                review::parse_repository(&body, scope)?;
                self.repository = body;
                self.phase = if self.stamp.trigger == "new_issue" {
                    Phase::BoardsPages { after: 0, pages: 0 }
                } else {
                    Phase::Pages {
                        skip: 0,
                        seen: HashSet::new(),
                        pages: 0,
                    }
                };
            }
            Phase::Pages { skip, seen, pages } => {
                let rows = super::collection_page(&body)?;
                if rows.is_empty() {
                    for run in &self.pending {
                        if !self.ids.contains(&run.number) {
                            self.ids.push(run.number);
                        }
                    }
                    self.phase = if self.ids.is_empty() {
                        Phase::Complete
                    } else {
                        Phase::Detail
                    };
                } else {
                    *pages += 1;
                    ensure!(*pages <= 1000, "Azure PR pagination limit exceeded");
                    let mut progress = false;
                    for row in rows {
                        let id = row["pullRequestId"]
                            .as_u64()
                            .filter(|id| *id > 0 && *id <= i32::MAX as u64)
                            .context("Invalid Azure PR ID")?;
                        if seen.insert(id) {
                            self.ids.push(id);
                            progress = true;
                        }
                    }
                    ensure!(progress, "Azure PR pagination made no progress");
                    *skip += rows.len();
                }
            }
            Phase::Detail => {
                review::parse_pr(&body, scope, self.ids[self.next])?;
                if review::eligible(&body, &source.account)? {
                    match review::source_scope_and_ref(source, scope, &body) {
                        Ok((source_scope, reference)) => {
                            self.phase = if source_scope != *scope {
                                Phase::ForkRepository {
                                    pr: body,
                                    scope: source_scope,
                                    reference,
                                }
                            } else {
                                Phase::Ref {
                                    pr: body,
                                    scope: source_scope,
                                    reference,
                                    continuation: None,
                                    seen: HashSet::new(),
                                    matched: None,
                                }
                            };
                        }
                        Err(error) if error.is::<review::AzureForkOutOfScope>() => {
                            self.next_detail()
                        }
                        Err(error) => return Err(error),
                    }
                } else {
                    self.obsolete.extend(
                        self.pending
                            .iter()
                            .filter(|run| run.number == self.ids[self.next])
                            .cloned(),
                    );
                    self.next_detail();
                }
            }
            Phase::ForkRepository {
                pr,
                scope,
                reference,
            } => {
                review::parse_repository(&body, scope)?;
                self.phase = Phase::Ref {
                    pr: pr.clone(),
                    scope: scope.clone(),
                    reference: reference.clone(),
                    continuation: None,
                    seen: HashSet::new(),
                    matched: None,
                };
            }
            Phase::Ref {
                pr,
                reference,
                continuation,
                seen,
                matched,
                ..
            } => {
                let rows = super::collection_page(&body)?;
                for row in rows {
                    if row["name"].as_str() == Some(reference) {
                        let sha = row["objectId"]
                            .as_str()
                            .filter(|sha| {
                                sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
                            })
                            .context("Invalid Azure ref SHA")?;
                        ensure!(matched.is_none(), "Duplicate Azure ref");
                        *matched = Some(sha.into());
                    }
                }
                if let Some(token) = response.continuation {
                    ensure!(
                        seen.len() < 1000 && seen.insert(token.clone()),
                        "Azure ref pagination repeated"
                    );
                    *continuation = Some(token);
                } else {
                    let head = matched.as_ref().context("Azure source ref absent")?;
                    let number = self.ids[self.next];
                    for run in self.pending.iter().filter(|run| run.number == number) {
                        let event = factory.store.detail(&run.id)?.event;
                        if !event.head_sha.eq_ignore_ascii_case(head) {
                            self.obsolete.push(run.clone());
                        }
                    }
                    if let Some(event) =
                        review::candidate(source, scope, &self.repository, pr, head)?
                    {
                        self.candidates.push(event);
                    }
                    self.next_detail();
                }
            }
            Phase::BoardsPages { after, pages } => {
                let rows = body["workItems"].as_array().context("Invalid WIQL page")?;
                if rows.is_empty() {
                    self.phase = if self.ids.is_empty() {
                        Phase::Complete
                    } else {
                        Phase::WorkItem
                    };
                } else {
                    *pages += 1;
                    ensure!(*pages <= 1000, "Azure Boards pagination limit exceeded");
                    for row in rows {
                        let id = row["id"]
                            .as_u64()
                            .filter(|id| *id > *after && *id <= i32::MAX as u64)
                            .context("Invalid WIQL pagination")?;
                        self.ids.push(id);
                        *after = id;
                    }
                }
            }
            Phase::WorkItem => {
                ensure!(
                    body["id"].as_u64() == Some(self.ids[self.next]),
                    "Azure Work Item ID mismatch"
                );
                let kind = body["fields"]["System.WorkItemType"]
                    .as_str()
                    .context("Missing Work Item type")?
                    .to_owned();
                self.phase = Phase::WorkStates { item: body, kind };
            }
            Phase::WorkStates { item, .. } => {
                if let Some(event) =
                    boards::candidate(source, scope, &self.repository, item, &body)?
                {
                    self.candidates.push(event);
                }
                self.next_detail();
            }
            Phase::Complete => {}
        }
        Ok(())
    }

    fn next_detail(&mut self) {
        self.next += 1;
        self.phase = if self.next == self.ids.len() {
            Phase::Complete
        } else if self.stamp.trigger == "new_issue" {
            Phase::WorkItem
        } else {
            Phase::Detail
        };
    }
}

impl AzureDevOps {
    pub(crate) async fn poll(factory: &Factory) -> Result<()> {
        factory
            .store
            .prune_expired_azure_rate_deadlines(chrono::Utc::now())?;
        let settings = factory.store.public_settings()?;
        let mut state = factory.azure_poll_state.lock().await;
        let mut active = HashSet::new();
        let mut errors = Vec::new();
        let mut scopes = Vec::new();
        for source in &settings.source_connectors {
            let Some(config) = &source.azure_devops else {
                continue;
            };
            scopes.extend(
                config
                    .repositories
                    .iter()
                    .map(|scope| (source, config, "pr_review", scope)),
            );
            scopes.extend(
                config
                    .boards
                    .iter()
                    .map(|scope| (source, config, "new_issue", scope)),
            );
        }
        if !scopes.is_empty() {
            let offset = state.next_scope % scopes.len();
            scopes.rotate_left(offset);
            state.next_scope = (offset + 1) % scopes.len();
        }
        let mut budget: HashMap<crate::AzureRateKey, usize> = HashMap::new();
        for (source, config, trigger, scope) in scopes {
            let Some(stamp) = factory.store.azure_scan_stamp(&source.id, scope, trigger)? else {
                continue;
            };
            let key = (source.id.clone(), trigger.to_owned(), scope.clone());
            active.insert(key.clone());
            let mut cursor = match state
                .cursors
                .remove(&key)
                .filter(|cursor| cursor.stamp == stamp)
            {
                Some(cursor) => cursor,
                None => {
                    let pending = if trigger == "pr_review" {
                        factory
                            .store
                            .pending_pr_reviews(&source.id)?
                            .into_iter()
                            .filter(|run| {
                                run.azure_devops.as_ref().is_some_and(|identity| {
                                    identity.scope() == *scope
                                        && identity.organization == config.organization
                                        && identity.actor_id == source.account
                                })
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    Cursor::new(stamp.clone(), pending)
                }
            };
            let result = async {
                let client = factory.azure(source).await?;
                let rate_key = crate::AzureRateKey::new(&config.organization, &source.account)?;
                let remaining = budget.entry(rate_key).or_insert(256);
                while *remaining > 0 {
                    if factory
                        .store
                        .azure_scan_stamp(&source.id, scope, trigger)?
                        .as_ref()
                        != Some(&stamp)
                    {
                        return Ok(false);
                    }
                    let Some(request) = cursor.request(source) else {
                        factory.enqueue_azure_scan(&stamp, &cursor.candidates, &cursor.obsolete)?;
                        return Ok(false);
                    };
                    let response = tokio::select! {
                        _ = factory.stop.cancelled() => return Ok(false),
                        response = client.poll_read(&request) => response?,
                    };
                    match response {
                        AzurePollRead::Deferred { .. } => return Ok(true),
                        AzurePollRead::Ready(response) => {
                            *remaining -= 1;
                            cursor.advance(source, response, factory)?
                        }
                    }
                }
                Ok::<_, anyhow::Error>(true)
            }
            .await;
            match result {
                Ok(true) => {
                    state.cursors.insert(key, cursor);
                }
                Ok(false) => {}
                Err(error) => {
                    errors.push(factory.redact(&format!("Azure DevOps {}: {error}", source.label)))
                }
            }
        }
        state.cursors.retain(|key, _| active.contains(key));
        ensure!(errors.is_empty(), "{}", errors.join("; "));
        Ok(())
    }
}
