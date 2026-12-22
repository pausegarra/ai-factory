use super::{
    review, AzureDevOps, AzureHttpStatus, AzureRateResponse, AzureRateStoreUnavailable,
    AzureRequestGate,
};
use crate::context::factory::application::{
    dto::issue_node_comment::{
        IssueNodeCommentReceipt, IssueNodeCommentRequest, IssueNodeCommentSnapshot,
    },
    interfaces::issue_node_comment_transport::{
        IssueNodeCommentFailure as Failure, IssueNodeCommentTransport,
    },
};
use crate::{AzureScanStamp, Factory, TriggerEvent};
use reqwest::{Method, Url};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct AzureCommentState {
    cursors: HashMap<String, Cursor>,
}
impl AzureCommentState {
    pub(crate) fn prune(&mut self, pending: &HashSet<String>, active: &HashSet<String>) {
        self.cursors.retain(|_, cursor| match &cursor.owner {
            CursorOwner::Outbox(key) => pending.contains(key),
            CursorOwner::Explicit(run) => active.contains(run),
        });
    }
}
#[derive(PartialEq, Eq)]
enum CursorOwner {
    Outbox(String),
    Explicit(String),
}

pub(crate) struct AzureCommentTransport {
    pub factory: std::sync::Arc<Factory>,
    pub snapshot: IssueNodeCommentSnapshot,
    pub job_key: String,
}

impl IssueNodeCommentTransport for AzureCommentTransport {
    fn deliver<'a>(
        &'a self,
        request: &'a IssueNodeCommentRequest,
        can_send: &'a (dyn Fn() -> bool + Send + Sync),
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<IssueNodeCommentReceipt, Failure>> + Send + 'a>,
    > {
        Box::pin(async move {
            let detail = self
                .factory
                .store
                .detail(&self.snapshot.run_id)
                .map_err(|_| Failure::RunUnavailable)?;
            if detail.event.azure_devops != self.snapshot.azure_devops
                || detail.event.number != self.snapshot.number
                || detail.event.origin_token_profile_id != self.snapshot.origin_token_profile_id
                || detail.event.actor != self.snapshot.actor
            {
                return Err(Failure::RunUnavailable);
            }
            deliver_with_owner(
                &self.factory,
                &detail.event,
                &request.marker,
                &request.body.replace(&request.marker, ""),
                can_send,
                CursorOwner::Outbox(self.job_key.clone()),
            )
            .await
        })
    }
}

struct Cursor {
    owner: CursorOwner,
    stamp: AzureScanStamp,
    digest: String,
    phase: Phase,
    project: Option<String>,
    continuation: Option<String>,
    tokens: HashSet<String>,
    found: Option<u64>,
    listed_count: u64,
    total_count: Option<u64>,
}
#[derive(PartialEq, Eq)]
enum Phase {
    Actor,
    Repository,
    Item,
    List,
    Send,
}

fn classify(error: anyhow::Error) -> Failure {
    if let Some(error) = error.downcast_ref::<AzureRateStoreUnavailable>() {
        return Failure::Deferred(error.resume_at);
    }
    if error.downcast_ref::<super::AzureRequestNotSent>().is_some() {
        return Failure::CredentialUnavailable;
    }
    if error.downcast_ref::<AzureHttpStatus>().is_some() {
        return Failure::HttpRejected;
    }
    Failure::Transport
}
type Continuation = Result<Option<String>, Failure>;

async fn request(
    client: &AzureDevOps,
    method: Method,
    url: Url,
    body: Option<&Value>,
) -> Result<(Value, Continuation), Failure> {
    let permit = match client.try_acquire_request().map_err(classify)? {
        AzureRequestGate::Acquired(permit) => permit,
        AzureRequestGate::Deferred { resume_at } => return Err(Failure::Deferred(resume_at)),
    };
    let response = match client
        .send_acquired(permit, method, url, body)
        .await
        .map_err(classify)?
    {
        AzureRateResponse::Response(response) => response,
        AzureRateResponse::RateLimited { resume_at } => return Err(Failure::Deferred(resume_at)),
    };
    let continuation = response
        .headers()
        .get("x-ms-continuationtoken")
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| Failure::PaginationIncomplete)
        .and_then(|token| {
            if token
                .as_deref()
                .is_some_and(|token| token.trim().is_empty())
            {
                Err(Failure::PaginationIncomplete)
            } else {
                Ok(token)
            }
        });
    let value = response
        .json()
        .await
        .map_err(|_| Failure::InvalidResponse)?;
    Ok((value, continuation))
}
#[derive(Debug, PartialEq, Eq)]
enum ReceiptMatch {
    Absent,
    Incomplete(Option<u64>),
    InvalidIdentity,
    Verified(u64),
}

fn matching(
    comment: &Value,
    marker: &str,
    actor: &str,
    digest: &str,
    work_item: u64,
) -> Result<ReceiptMatch, Failure> {
    let text = comment["text"].as_str().unwrap_or_default();
    if !text.lines().any(|line| line == marker) {
        return Ok(ReceiptMatch::Absent);
    }
    if comment
        .get("workItemId")
        .is_some_and(|id| id.as_u64() != Some(work_item))
        || comment["isDeleted"].as_bool() == Some(true)
        || format!("{:x}", Sha256::digest(text.as_bytes())) != digest
    {
        return Err(Failure::InvalidResponse);
    }
    // A successful POST may omit the author. A contradictory author is
    // invalid, while an incomplete receipt must be verified via the list.
    let author = match &comment["createdBy"] {
        Value::Null => &Value::Null,
        Value::Object(identity) => identity.get("id").unwrap_or(&Value::Null),
        _ => return Err(Failure::InvalidResponse),
    };
    let author_missing = match author {
        Value::Null => true,
        Value::String(id) if id.is_empty() => true,
        Value::String(id) if id.eq_ignore_ascii_case(actor) => false,
        _ => return Err(Failure::InvalidResponse),
    };
    // Azure's Comment schema uses id; its REST examples use commentId.
    let positive_id = |value: &Value| match value {
        Value::Null => Ok(None),
        Value::Number(_) => value
            .as_u64()
            .map(|id| (id > 0).then_some(id))
            .ok_or(Failure::InvalidResponse),
        _ => Err(Failure::InvalidResponse),
    };
    let id = match (comment.get("id"), comment.get("commentId")) {
        (Some(id), Some(alias)) => match (positive_id(id), positive_id(alias)) {
            (Ok(id), Ok(alias)) if id == alias => Ok(id),
            _ => Err(Failure::InvalidResponse),
        },
        (Some(id), None) | (None, Some(id)) => positive_id(id),
        (None, None) => Ok(None),
    };
    let Ok(id) = id else {
        return Ok(ReceiptMatch::InvalidIdentity);
    };
    Ok(match (author_missing, id) {
        (false, Some(id)) => ReceiptMatch::Verified(id),
        _ => ReceiptMatch::Incomplete(id),
    })
}
pub(crate) async fn deliver(
    factory: &Factory,
    event: &TriggerEvent,
    run: &str,
    slot: &str,
    body: &str,
    can_send: &(dyn Fn() -> bool + Send + Sync),
) -> Result<IssueNodeCommentReceipt, Failure> {
    deliver_with_owner(
        factory,
        event,
        slot,
        body,
        can_send,
        CursorOwner::Explicit(run.into()),
    )
    .await
}

async fn deliver_with_owner(
    factory: &Factory,
    event: &TriggerEvent,
    slot: &str,
    body: &str,
    can_send: &(dyn Fn() -> bool + Send + Sync),
    owner: CursorOwner,
) -> Result<IssueNodeCommentReceipt, Failure> {
    let identity = event.azure_devops.as_ref().ok_or(Failure::RunUnavailable)?;
    let scope = identity.scope();
    let settings = factory.store.public_settings().map_err(classify)?;
    let source = settings
        .source_for_event(event)
        .map_err(|_| Failure::CredentialUnavailable)?;
    let stamp = factory
        .store
        .azure_comment_stamp(&source.id, &scope)
        .map_err(classify)?
        .ok_or(Failure::CredentialUnavailable)?;
    let client = factory.azure(source).await.map_err(classify)?;
    let key = format!(
        "azure-wit-comment:{:x}",
        Sha256::digest(
            json!([
                identity.organization,
                identity.project_id,
                event.number,
                event.actor,
                slot
            ])
            .to_string()
        )
    );
    let marker = format!(
        "AI Factory comment: {}",
        key.trim_start_matches("azure-wit-comment:")
    );
    if body
        .lines()
        .any(|line| line.starts_with("AI Factory comment:"))
    {
        return Err(Failure::InvalidResponse);
    }
    let text = factory.redact(&format!("{}\n\n{marker}", body.trim_end()));
    let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
    let mut cursor = factory
        .azure_comment_state
        .lock()
        .await
        .cursors
        .remove(&key)
        .filter(|cursor| cursor.stamp == stamp && cursor.digest == digest && cursor.owner == owner)
        .unwrap_or_else(|| Cursor {
            owner,
            stamp: stamp.clone(),
            digest: digest.clone(),
            phase: Phase::Actor,
            project: None,
            continuation: None,
            tokens: HashSet::new(),
            found: None,
            listed_count: 0,
            total_count: None,
        });
    let result = async {
        loop {
            if !can_send() {
                return Err(Failure::RunUnavailable);
            }
            if factory
                .store
                .azure_comment_stamp(&source.id, &scope)
                .map_err(classify)?
                .as_ref()
                != Some(&stamp)
            {
                return Err(Failure::CredentialUnavailable);
            }
            match cursor.phase {
                Phase::Actor => {
                    let url = client.url(&["_apis", "connectionData"]).map_err(classify)?;
                    let (value, header) = request(&client, Method::GET, url, None).await?;
                    header?;
                    super::parse_actor(&value, &event.actor).map_err(|_| Failure::ActorMismatch)?;
                    cursor.phase = Phase::Repository;
                }
                Phase::Repository => {
                    let mut url = client
                        .url(&[
                            &scope.project_id,
                            "_apis",
                            "git",
                            "repositories",
                            &scope.repository_id,
                        ])
                        .map_err(classify)?;
                    url.query_pairs_mut().append_pair("api-version", "7.1");
                    let (value, header) = request(&client, Method::GET, url, None).await?;
                    header?;
                    review::parse_repository(&value, &scope).map_err(classify)?;
                    cursor.project = value["project"]["name"].as_str().map(str::to_owned);
                    cursor.phase = Phase::Item;
                }
                Phase::Item => {
                    let mut url = client
                        .url(&[
                            &scope.project_id,
                            "_apis",
                            "wit",
                            "workitems",
                            &event.number.to_string(),
                        ])
                        .map_err(classify)?;
                    url.query_pairs_mut().append_pair("api-version", "7.1");
                    let (value, header) = request(&client, Method::GET, url, None).await?;
                    header?;
                    if value["id"].as_u64() != Some(event.number)
                        || value["fields"]["System.TeamProject"].as_str()
                            != cursor.project.as_deref()
                        || !value["fields"]["System.CreatedBy"]["id"]
                            .as_str()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&event.actor))
                    {
                        return Err(Failure::ActorMismatch);
                    }
                    cursor.phase = Phase::List;
                }
                Phase::List => {
                    let mut url = client
                        .url(&[
                            &scope.project_id,
                            "_apis",
                            "wit",
                            "workItems",
                            &event.number.to_string(),
                            "comments",
                        ])
                        .map_err(classify)?;
                    url.query_pairs_mut()
                        .append_pair("api-version", "7.1-preview.4")
                        .append_pair("$top", "100")
                        .append_pair("includeDeleted", "false");
                    if let Some(token) = &cursor.continuation {
                        client.ensure_credential_free(token).map_err(classify)?;
                        url.query_pairs_mut()
                            .append_pair("continuationToken", token);
                    }
                    let (value, header) = request(&client, Method::GET, url, None).await?;
                    let comments = value["comments"]
                        .as_array()
                        .ok_or(Failure::InvalidResponse)?;
                    let mut invalid = false;
                    for comment in comments {
                        let (id, verified) =
                            match matching(comment, &marker, &event.actor, &digest, event.number) {
                                Ok(ReceiptMatch::Absent) => continue,
                                Ok(ReceiptMatch::Verified(id)) => (Some(id), true),
                                Ok(ReceiptMatch::Incomplete(id)) => (id, false),
                                Ok(ReceiptMatch::InvalidIdentity) => (None, false),
                                Err(_) => {
                                    invalid = true;
                                    continue;
                                }
                            };
                        // Observe every compatible row before rejecting the page.
                        // Invalid aliases establish uncertainty without a new ID.
                        let saved = factory
                            .store
                            .save_azure_comment_identity(&key, &digest, id, false)
                            .map_err(classify)?;
                        if !saved || !verified || cursor.found.is_some() {
                            invalid = true;
                        } else {
                            cursor.found = id;
                        }
                    }
                    if invalid {
                        return Err(Failure::InvalidResponse);
                    }
                    if value
                        .get("count")
                        .is_some_and(|count| count.as_u64() != Some(comments.len() as u64))
                    {
                        return Err(Failure::PaginationIncomplete);
                    }
                    cursor.listed_count += comments.len() as u64;
                    if let Some(total) = value.get("totalCount") {
                        let total = total.as_u64().ok_or(Failure::PaginationIncomplete)?;
                        if cursor.total_count.is_some_and(|previous| previous != total) {
                            return Err(Failure::PaginationIncomplete);
                        }
                        cursor.total_count = Some(total);
                    }
                    if cursor
                        .total_count
                        .is_some_and(|total| cursor.listed_count > total)
                    {
                        return Err(Failure::PaginationIncomplete);
                    }
                    let header = header?;
                    let body_token = match value.get("continuationToken") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(token)) if token.is_empty() => None,
                        Some(Value::String(token)) if !token.trim().is_empty() => {
                            Some(token.clone())
                        }
                        _ => return Err(Failure::PaginationIncomplete),
                    };
                    if header.is_some() && body_token.is_some() && header != body_token {
                        return Err(Failure::PaginationIncomplete);
                    }
                    let token = header.or(body_token);
                    match value.get("nextPage") {
                        None | Some(Value::Null) => {}
                        Some(Value::String(_)) if token.is_some() => {}
                        _ => return Err(Failure::PaginationIncomplete),
                    }
                    // Continue only through the scoped endpoint, never the supplied nextPage URL.
                    if let Some(token) = token {
                        if cursor.tokens.len() >= 1000 || !cursor.tokens.insert(token.clone()) {
                            return Err(Failure::PaginationIncomplete);
                        }
                        cursor.continuation = Some(token);
                    } else {
                        if cursor
                            .total_count
                            .is_some_and(|total| cursor.listed_count != total)
                        {
                            return Err(Failure::PaginationIncomplete);
                        }
                        cursor.phase = Phase::Send;
                    }
                }
                Phase::Send => {
                    let stored = factory.store.observation(&key).map_err(classify)?;
                    if let Some(previous) = &stored {
                        if previous["digest"].as_str() != Some(&digest) {
                            return Err(Failure::InvalidResponse);
                        }
                    }
                    if let Some(id) = cursor.found {
                        if !factory
                            .store
                            .save_azure_comment_identity(&key, &digest, Some(id), true)
                            .map_err(classify)?
                        {
                            return Err(Failure::InvalidResponse);
                        }
                        return Ok(IssueNodeCommentReceipt {
                            comment_id: id,
                            html_url: None,
                        });
                    }
                    if stored
                        .as_ref()
                        .is_some_and(|value| value["state"] != "rejected")
                    {
                        return Err(Failure::InvalidResponse);
                    }
                    let permit = match client.try_acquire_request().map_err(classify)? {
                        AzureRequestGate::Acquired(permit) => permit,
                        AzureRequestGate::Deferred { resume_at } => {
                            return Err(Failure::Deferred(resume_at))
                        }
                    };
                    if !can_send()
                        || factory
                            .store
                            .azure_comment_stamp(&source.id, &scope)
                            .map_err(classify)?
                            .as_ref()
                            != Some(&stamp)
                    {
                        return Err(Failure::RunUnavailable);
                    }
                    let mut url = client
                        .url(&[
                            &scope.project_id,
                            "_apis",
                            "wit",
                            "workItems",
                            &event.number.to_string(),
                            "comments",
                        ])
                        .map_err(classify)?;
                    url.query_pairs_mut()
                        .append_pair("api-version", "7.1-preview.4")
                        .append_pair("format", "markdown");
                    if !factory
                        .store
                        .claim_azure_comment(&key, &digest)
                        .map_err(classify)?
                    {
                        return Err(Failure::InvalidResponse);
                    }
                    if !can_send() {
                        factory
                            .store
                            .observe(&key, &json!({"digest":digest,"state":"rejected"}))
                            .map_err(classify)?;
                        return Err(Failure::RunUnavailable);
                    }
                    let response = if factory
                        .store
                        .azure_comment_stamp(&source.id, &scope)
                        .ok()
                        .flatten()
                        .as_ref()
                        != Some(&stamp)
                    {
                        Err(super::AzureRequestNotSent.into())
                    } else {
                        client
                            .send_for_event(
                                permit,
                                Method::POST,
                                url,
                                Some(&json!({"text":text})),
                                Some(event),
                            )
                            .await
                    };
                    match response {
                        Ok(AzureRateResponse::Response(response)) => {
                            if let Ok(value) = response.json::<Value>().await {
                                match matching(&value, &marker, &event.actor, &digest, event.number)
                                {
                                    Ok(ReceiptMatch::Verified(id)) => {
                                        if !factory
                                            .store
                                            .save_azure_comment_identity(
                                                &key,
                                                &digest,
                                                Some(id),
                                                true,
                                            )
                                            .map_err(classify)?
                                        {
                                            return Err(Failure::InvalidResponse);
                                        }
                                        return Ok(IssueNodeCommentReceipt {
                                            comment_id: id,
                                            html_url: None,
                                        });
                                    }
                                    Ok(ReceiptMatch::Incomplete(Some(id))) => {
                                        if !factory
                                            .store
                                            .save_azure_comment_identity(
                                                &key,
                                                &digest,
                                                Some(id),
                                                false,
                                            )
                                            .map_err(classify)?
                                        {
                                            return Err(Failure::InvalidResponse);
                                        }
                                    }
                                    Ok(
                                        ReceiptMatch::InvalidIdentity
                                        | ReceiptMatch::Incomplete(None)
                                        | ReceiptMatch::Absent,
                                    )
                                    | Err(_) => {}
                                }
                            }
                            // The POST may have succeeded. Resume reconciliation instead
                            // of consuming an attempt while a shared deadline is active.
                        }
                        Ok(AzureRateResponse::RateLimited { resume_at }) => {
                            factory
                                .store
                                .observe(&key, &json!({"digest":digest,"state":"rejected"}))
                                .map_err(classify)?;
                            cursor.phase = Phase::Actor;
                            cursor.continuation = None;
                            cursor.tokens.clear();
                            cursor.found = None;
                            cursor.listed_count = 0;
                            cursor.total_count = None;
                            return Err(Failure::Deferred(resume_at));
                        }
                        Err(error) => {
                            if super::definitive_rejection(&error) {
                                factory
                                    .store
                                    .observe(&key, &json!({"digest":digest,"state":"rejected"}))
                                    .map_err(classify)?;
                                return Err(classify(error));
                            }
                            if let Some(error) = error.downcast_ref::<AzureRateStoreUnavailable>() {
                                cursor.phase = Phase::List;
                                cursor.continuation = None;
                                cursor.tokens.clear();
                                cursor.found = None;
                                cursor.listed_count = 0;
                                cursor.total_count = None;
                                return Err(Failure::Deferred(error.resume_at));
                            }
                            // A lost response or server error is ambiguous; only read
                            // comments now. A missing marker never authorizes another POST.
                        }
                    }
                    cursor.phase = Phase::List;
                    cursor.continuation = None;
                    cursor.tokens.clear();
                    cursor.found = None;
                    cursor.listed_count = 0;
                    cursor.total_count = None;
                }
            }
        }
    }
    .await;
    if matches!(result, Err(Failure::Deferred(_))) {
        factory
            .azure_comment_state
            .lock()
            .await
            .cursors
            .insert(key, cursor);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferred_cursor_pruning_preserves_only_pending_jobs() {
        let cursor = |job: &str| Cursor {
            owner: CursorOwner::Outbox(job.into()),
            stamp: AzureScanStamp {
                source_id: "source".into(),
                scope: crate::AzureRepositoryScope {
                    project_id: "project".into(),
                    repository_id: "repo".into(),
                },
                trigger: "new_issue".into(),
                binding: "binding".into(),
                signature: "signature".into(),
            },
            digest: "digest".into(),
            phase: Phase::List,
            project: None,
            continuation: Some("page".into()),
            tokens: HashSet::new(),
            found: None,
            listed_count: 0,
            total_count: None,
        };
        let mut state = AzureCommentState::default();
        state.cursors.insert("deleted".into(), cursor("gone"));
        state.cursors.insert("kept".into(), cursor("pending"));
        let mut explicit = cursor("unused");
        explicit.owner = CursorOwner::Explicit("cancelled-run".into());
        state.cursors.insert("explicit".into(), explicit);
        state.prune(&HashSet::from(["pending".into()]), &HashSet::new());
        assert!(!state.cursors.contains_key("explicit"));
        assert!(!state.cursors.contains_key("deleted"));
        assert_eq!(state.cursors["kept"].continuation.as_deref(), Some("page"));
    }

    #[test]
    fn comment_receipt_accepts_both_id_fields_and_rejects_conflicts() {
        let marker = "AI Factory comment: marker";
        let digest = format!("{:x}", Sha256::digest(marker.as_bytes()));
        for fields in [
            json!({"id":5}),
            json!({"commentId":5}),
            json!({"id":5,"commentId":5}),
        ] {
            let mut comment = json!({"workItemId":17,"text":marker,"createdBy":{"id":"actor"}});
            comment
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            assert_eq!(
                matching(&comment, marker, "actor", &digest, 17).unwrap(),
                ReceiptMatch::Verified(5)
            );
        }
        for fields in [
            json!({"id":5,"commentId":6}),
            json!({"id":5,"commentId":0}),
            json!({"id":0,"commentId":5}),
            json!({"id":5,"commentId":null}),
            json!({"id":"5"}),
            json!({"commentId":-1}),
            json!({"id":1.5}),
            json!({"commentId":true}),
        ] {
            let mut comment = json!({"workItemId":17,"text":marker,"createdBy":{"id":"actor"}});
            comment
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            assert_eq!(
                matching(&comment, marker, "actor", &digest, 17).unwrap(),
                ReceiptMatch::InvalidIdentity
            );
        }
    }

    #[test]
    fn comment_receipt_without_positive_identifier_is_incomplete() {
        let marker = "AI Factory comment: marker";
        let digest = format!("{:x}", Sha256::digest(marker.as_bytes()));
        for fields in [json!({}), json!({"id":null}), json!({"commentId":0})] {
            let mut comment = json!({"workItemId":17,"text":marker,"createdBy":{"id":"actor"}});
            comment
                .as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            assert_eq!(
                matching(&comment, marker, "actor", &digest, 17).unwrap(),
                ReceiptMatch::Incomplete(None)
            );
        }
    }

    #[test]
    fn comment_receipt_distinguishes_missing_and_contradictory_author() {
        let marker = "AI Factory comment: marker";
        let digest = format!("{:x}", Sha256::digest(marker.as_bytes()));
        for author in [Value::Null, json!({}), json!({"id":null}), json!({"id":""})] {
            let comment = json!({"id":5,"text":marker,"createdBy":author});
            assert_eq!(
                matching(&comment, marker, "actor", &digest, 17).unwrap(),
                ReceiptMatch::Incomplete(Some(5))
            );
        }
        for author in [json!({"id":"other"}), json!({"id":5}), json!("actor")] {
            let comment = json!({"id":5,"text":marker,"createdBy":author});
            assert!(matching(&comment, marker, "actor", &digest, 17).is_err());
        }
    }

    #[test]
    fn comment_receipt_must_belong_to_requested_item() {
        let marker = "AI Factory comment: marker";
        let digest = format!("{:x}", Sha256::digest(marker.as_bytes()));
        let comment =
            json!({"id": 5, "workItemId": 18, "text": marker, "createdBy": {"id": "actor"}});
        assert!(matching(&comment, marker, "actor", &digest, 17).is_err());
    }
}
