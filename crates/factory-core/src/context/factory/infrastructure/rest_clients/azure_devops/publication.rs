use super::{review, AzureDevOps, AzureRateResponse};
use crate::{Factory, Result, TriggerEvent};
use anyhow::{ensure, Context};
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub use crate::context::factory::infrastructure::repositories::azure_review_actions::azure_review_action_key;
use crate::context::factory::infrastructure::repositories::azure_review_actions::{
    AzureReviewAction as Action, AzureReviewActionState as State,
};

fn digest(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

fn action_marker(key: &str) -> String {
    format!(
        "AI Factory action: {}",
        key.trim_start_matches("azure-action:")
    )
}

struct ReceiptCandidate {
    thread_id: Option<u64>,
    comment_id: Option<u64>,
    author_verified: bool,
}

impl ReceiptCandidate {
    fn agrees_with(&self, action: &Action) -> bool {
        action
            .expected_thread_id
            .is_none_or(|id| self.thread_id == Some(id))
            && action
                .expected_comment_id
                .is_none_or(|id| self.comment_id == Some(id))
    }

    fn merge_identity(&self, action: &mut Action) -> Result<()> {
        ensure!(
            self.agrees_with(action),
            "Azure review receipt conflicts with stored identity"
        );
        action.expected_thread_id = self.thread_id;
        action.expected_comment_id = self.comment_id;
        Ok(())
    }

    fn confirmed(&self) -> Option<State> {
        if !self.author_verified {
            return None;
        }
        Some(State::Confirmed {
            thread_id: self.thread_id?,
            comment_id: self.comment_id?,
        })
    }
}

fn receipt_id(value: &Value) -> Result<Option<u64>> {
    match value {
        Value::Null => Ok(None),
        Value::Number(_) => {
            let id = value.as_u64().context("Invalid Azure receipt ID")?;
            Ok((id > 0).then_some(id))
        }
        _ => anyhow::bail!("Invalid Azure receipt ID"),
    }
}

fn receipt_candidate(
    threads: &[Value],
    marker: &str,
    actor: &str,
    action: &Action,
    allow_incomplete: bool,
) -> Result<Option<ReceiptCandidate>> {
    let mut found = None;
    scan_receipt_candidates(threads, marker, actor, action, allow_incomplete, &mut found)?;
    Ok(found)
}

// Observe the whole page even when a row prevents confirmation. Retain
// compatible identity evidence without combining IDs from different receipts.
fn scan_receipt_candidates(
    threads: &[Value],
    marker: &str,
    actor: &str,
    action: &Action,
    allow_incomplete: bool,
    found: &mut Option<ReceiptCandidate>,
) -> Result<()> {
    let mut error = None;
    for thread in threads {
        let comments = match &thread["comments"] {
            Value::Array(comments) => comments,
            Value::Null if allow_incomplete => continue,
            _ => {
                error.get_or_insert_with(|| anyhow::anyhow!("Invalid Azure thread comments"));
                continue;
            }
        };
        for comment in comments {
            let content = comment["content"].as_str().unwrap_or_default();
            if !content.lines().any(|line| line == marker) {
                continue;
            }
            if thread["isDeleted"].as_bool() == Some(true)
                || comment["isDeleted"].as_bool() == Some(true)
                || digest(content) != action.digest
            {
                error.get_or_insert_with(|| {
                    anyhow::anyhow!("Azure review marker conflicts with stored action")
                });
                continue;
            }
            let author = match &comment["author"] {
                Value::Null => &Value::Null,
                Value::Object(identity) => identity.get("id").unwrap_or(&Value::Null),
                _ => {
                    error.get_or_insert_with(|| {
                        anyhow::anyhow!("Azure review marker conflicts with stored author")
                    });
                    continue;
                }
            };
            let author_verified = match author {
                Value::Null => false,
                Value::String(id) if id.is_empty() => false,
                Value::String(id) if id.eq_ignore_ascii_case(actor) => true,
                _ => {
                    error.get_or_insert_with(|| {
                        anyhow::anyhow!("Azure review marker conflicts with stored author")
                    });
                    continue;
                }
            };
            let mut observed_id = |value: &Value| match receipt_id(value) {
                Ok(id) => id,
                Err(invalid) => {
                    error.get_or_insert(invalid);
                    None
                }
            };
            let candidate = ReceiptCandidate {
                thread_id: observed_id(&thread["id"]),
                comment_id: observed_id(&comment["id"]),
                author_verified,
            };
            // Every enrichment must come from a row that attests to all
            // previously stored IDs, including observations on earlier pages.
            if !candidate.agrees_with(action) {
                error.get_or_insert_with(|| {
                    anyhow::anyhow!("Azure review receipt conflicts with stored identity")
                });
                continue;
            }
            if let Some(previous) = found {
                error.get_or_insert_with(|| {
                    anyhow::anyhow!("Azure review marker conflicts with stored action")
                });
                // A later row may establish more of the same identity.
                // Keep known IDs when another row contradicts or omits them.
                if previous
                    .thread_id
                    .is_none_or(|id| candidate.thread_id == Some(id))
                    && previous
                        .comment_id
                        .is_none_or(|id| candidate.comment_id == Some(id))
                {
                    *previous = candidate;
                }
            } else {
                *found = Some(candidate);
            }
        }
    }
    error.map_or(Ok(()), Err)
}

// A compatible marker establishes any positive IDs even if the author or
// another ID is missing. Keep the claim uncertain until all fields verify.
fn reconcile_candidate(
    factory: &Factory,
    key: &str,
    action: &mut Action,
    candidate: ReceiptCandidate,
) -> Result<bool> {
    candidate.merge_identity(action)?;
    if let Some(confirmed) = candidate.confirmed() {
        action.state = confirmed;
        factory.store.save_azure_review_action(key, action)?;
        Ok(true)
    } else {
        factory.store.save_azure_review_action(key, action)?;
        Ok(false)
    }
}

// Observe compatible IDs before fetching another page. An already confirmed
// action retains its state, and a new observation remains Sending until the
// complete collection establishes a unique, fully verified receipt.
fn remember_candidate(
    factory: &Factory,
    key: &str,
    action: &mut Action,
    candidate: &ReceiptCandidate,
) -> Result<()> {
    candidate.merge_identity(action)?;
    factory.store.save_azure_review_action(key, action)?;
    Ok(())
}

impl AzureDevOps {
    fn threads_url(&self, event: &TriggerEvent) -> Result<reqwest::Url> {
        let identity = event
            .azure_devops
            .as_ref()
            .context("Missing Azure identity")?;
        let mut url = self.url(&[
            &identity.project_id,
            "_apis",
            "git",
            "repositories",
            &identity.repository_id,
            "pullrequests",
            &event.number.to_string(),
            "threads",
        ])?;
        url.query_pairs_mut().append_pair("api-version", "7.1");
        Ok(url)
    }

    async fn reconcile_thread_list(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
        url: reqwest::Url,
        key: &str,
        action: &mut Action,
        historical: &mut [(String, Action)],
    ) -> Result<Option<ReceiptCandidate>> {
        let marker = action_marker(key);
        let threads = self
            .get_collection_observing(url, |page| {
                // Older snapshots keep their own receipts, even when a later
                // page fails. A conflicting historical marker cannot consume
                // or prevent an independent current action.
                for (old_key, previous) in historical.iter_mut() {
                    if previous.state != State::Sending {
                        continue;
                    }
                    let mut candidate = None;
                    // Historical conflicts remain local to the old action.
                    // Preserve a compatible identity even if the page has
                    // another invalid marker; full-list verification follows.
                    let _ = scan_receipt_candidates(
                        page,
                        &action_marker(old_key),
                        &event.actor,
                        previous,
                        false,
                        &mut candidate,
                    );
                    if let Some(candidate) = candidate {
                        remember_candidate(factory, old_key, previous, &candidate)?;
                    }
                }
                let mut candidate = None;
                let scanned = scan_receipt_candidates(
                    page,
                    &marker,
                    &event.actor,
                    action,
                    false,
                    &mut candidate,
                );
                if let Some(candidate) = candidate {
                    remember_candidate(factory, key, action, &candidate)?;
                }
                scanned?;
                Ok(())
            })
            .await?;

        // Only a complete collection can establish uniqueness and confirm a
        // receipt. Cross-page duplicates are checked by the same parser.
        for (old_key, previous) in historical.iter_mut() {
            if previous.state != State::Sending {
                continue;
            }
            if let Ok(Some(candidate)) = receipt_candidate(
                &threads,
                &action_marker(old_key),
                &event.actor,
                previous,
                false,
            ) {
                reconcile_candidate(factory, old_key, previous, candidate)?;
            }
        }
        receipt_candidate(&threads, &marker, &event.actor, action, false)
    }

    pub(crate) async fn publish_actions(
        &self,
        factory: &Factory,
        event: &TriggerEvent,
        run: &str,
        node: &str,
        result: &Value,
    ) -> Result<()> {
        ensure!(
            event.trigger_id == "pr_review",
            "Azure review action requires a PR review"
        );
        let data = &result["data"];
        ensure!(
            ["publish", "update_pr", "merge", "release", "bump_version"]
                .iter()
                .all(|key| data[*key].is_null()),
            "Unsupported Azure review action"
        );
        let status = result["status"].as_str().unwrap_or_default();
        let mut actions = Vec::new();
        if !data["review"].is_null() {
            let decision = data["review"]["event"]
                .as_str()
                .context("Missing Azure review decision")?;
            ensure!(
                matches!(decision, "APPROVE" | "REQUEST_CHANGES" | "COMMENT")
                    && (status == "succeeded" || status == "blocked" && decision != "APPROVE"),
                "Invalid Azure review decision or status"
            );
            actions.push((
                "review",
                decision,
                data["review"]["body"]
                    .as_str()
                    .context("Missing Azure review body")?,
            ));
        }
        if !data["comment"].is_null() {
            ensure!(
                matches!(status, "blocked" | "succeeded"),
                "Invalid Azure comment status"
            );
            actions.push((
                "comment",
                "COMMENT",
                data["comment"].as_str().context("Missing Azure comment")?,
            ));
        }
        ensure!(
            actions.iter().all(|(_, _, body)| !body.trim().is_empty()),
            "Empty Azure review body"
        );
        for (kind, decision, body) in actions {
            let snapshot = review::check_snapshot_with_client(factory, event, run, self).await?;
            let key = azure_review_action_key(event, &snapshot, node, kind);
            let marker = action_marker(&key);
            let body = factory.redact(body);
            let body = super::super::github::review_markdown::format_review(&body);
            ensure!(
                !body
                    .lines()
                    .any(|line| line.starts_with("AI Factory action:")),
                "Reserved Azure review marker in result"
            );
            let content = format!("AI Factory · {decision}\n\nReviewed head: {}\nChecked base: {}\nDecision applies to the checked revision only. Azure reviewer vote is unchanged.\n\n{body}\n\n{marker}", snapshot.head_sha, snapshot.base_sha);
            let content = factory.redact(&content);
            ensure!(
                content.lines().any(|line| line == marker),
                "Azure review marker cannot be safely published"
            );
            let mut action = Action {
                snapshot,
                decision: decision.into(),
                digest: digest(&content),
                state: State::Sending,
                expected_thread_id: None,
                expected_comment_id: None,
            };
            let stored = factory.store.azure_review_action(&key)?;
            if let Some(previous) = &stored {
                ensure!(
                    previous.digest == action.digest && previous.decision == action.decision,
                    "Azure review action differs from prior result"
                );
                action.expected_thread_id = previous.expected_thread_id;
                action.expected_comment_id = previous.expected_comment_id;
                if matches!(previous.state, State::Confirmed { .. }) {
                    action.state = previous.state.clone();
                }
            }
            let url = self.threads_url(event)?;
            let mut historical: Vec<_> = factory
                .store
                .azure_review_actions_for_head(event, node, kind)?
                .into_iter()
                .filter(|(old_key, previous)| old_key != &key && previous.state == State::Sending)
                .collect();
            if let Some(candidate) = self
                .reconcile_thread_list(
                    factory,
                    event,
                    url.clone(),
                    &key,
                    &mut action,
                    &mut historical,
                )
                .await?
            {
                ensure!(
                    reconcile_candidate(factory, &key, &mut action, candidate)?,
                    "Incomplete Azure review receipt"
                );
                review::check_snapshot_with_client(factory, event, run, self).await?;
                continue;
            }
            ensure!(
                stored
                    .as_ref()
                    .is_none_or(|previous| previous.state == State::Rejected),
                "Azure review action remains uncertain or missing"
            );
            let (permit, ()) = self
                .acquire_validated(|| async {
                    review::check_snapshot_with_client(factory, event, run, self).await?;
                    Ok(())
                })
                .await?;
            ensure!(
                factory.store.claim_azure_review_action(&key, &action)?,
                "Azure review action already claimed"
            );
            let payload = json!({"comments":[{"parentCommentId":0,"content":content,"commentType":1}],"status":1});
            match self
                .send_for_event(
                    permit,
                    Method::POST,
                    url.clone(),
                    Some(&payload),
                    Some(event),
                )
                .await
            {
                Ok(AzureRateResponse::Response(response)) => {
                    let mut candidate = None;
                    if let Ok(thread) = response.json::<Value>().await {
                        let scanned = scan_receipt_candidates(
                            &[thread],
                            &marker,
                            &event.actor,
                            &action,
                            true,
                            &mut candidate,
                        );
                        if let Some(candidate) = &candidate {
                            remember_candidate(factory, &key, &mut action, candidate)?;
                        }
                        scanned?;
                    }
                    let confirmed = match candidate {
                        Some(candidate) => {
                            reconcile_candidate(factory, &key, &mut action, candidate)?
                        }
                        None => false,
                    };
                    if !confirmed {
                        let candidate = self
                            .reconcile_thread_list(
                                factory,
                                event,
                                url.clone(),
                                &key,
                                &mut action,
                                &mut historical,
                            )
                            .await?
                            .context("Azure review thread not confirmed")?;
                        ensure!(
                            reconcile_candidate(factory, &key, &mut action, candidate)?,
                            "Incomplete Azure review receipt"
                        );
                    }
                }
                Ok(AzureRateResponse::RateLimited { .. }) => {
                    action.state = State::Rejected;
                    factory.store.save_azure_review_action(&key, &action)?;
                    anyhow::bail!("Azure review deferred by rate limit; retry");
                }
                Err(error) => {
                    if super::definitive_rejection(&error) {
                        action.state = State::Rejected;
                        factory.store.save_azure_review_action(&key, &action)?;
                    }
                    return Err(error);
                }
            }
            review::check_snapshot_with_client(factory, event, run, self).await?;
        }
        Ok(())
    }
}
