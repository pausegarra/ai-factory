use super::store::Store;
use crate::{AzureReviewSnapshot, Result, TriggerEvent};
use anyhow::ensure;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

pub fn azure_review_action_key(
    event: &TriggerEvent,
    snapshot: &AzureReviewSnapshot,
    node: &str,
    kind: &str,
) -> String {
    let identity = json!([
        "v1",
        event.repository.to_ascii_lowercase(),
        event.number,
        event.actor.to_ascii_lowercase(),
        snapshot.head_sha.to_ascii_lowercase(),
        snapshot.base_sha.to_ascii_lowercase(),
        snapshot.source_repository.to_ascii_lowercase(),
        snapshot.source_ref,
        snapshot.target_repository.to_ascii_lowercase(),
        snapshot.target_ref,
        node,
        kind
    ]);
    format!(
        "azure-action:{:x}",
        Sha256::digest(identity.to_string().as_bytes())
    )
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum AzureReviewActionState {
    Sending,
    Confirmed { thread_id: u64, comment_id: u64 },
    Rejected,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AzureReviewAction {
    pub snapshot: AzureReviewSnapshot,
    pub decision: String,
    pub digest: String,
    pub state: AzureReviewActionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_thread_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_comment_id: Option<u64>,
}

impl AzureReviewAction {
    pub(crate) fn agrees_with(&self, confirmed: &AzureReviewActionState) -> bool {
        matches!(confirmed, AzureReviewActionState::Confirmed { thread_id, comment_id }
            if self.expected_thread_id.is_none_or(|id| id == *thread_id)
                && self.expected_comment_id.is_none_or(|id| id == *comment_id))
    }
}

fn read(db: &Connection, key: &str) -> Result<Option<AzureReviewAction>> {
    let raw: Option<String> = db
        .query_row("SELECT json FROM observations WHERE key=?1", [key], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(raw.map(|raw| serde_json::from_str(&raw)).transpose()?)
}
fn same_action(a: &AzureReviewAction, b: &AzureReviewAction) -> bool {
    a.snapshot == b.snapshot && a.decision == b.decision && a.digest == b.digest
}

impl Store {
    pub(crate) fn azure_review_action(&self, key: &str) -> Result<Option<AzureReviewAction>> {
        read(&self.db.lock().unwrap(), key)
    }

    pub(crate) fn azure_review_actions_for_head(
        &self,
        event: &TriggerEvent,
        node: &str,
        kind: &str,
    ) -> Result<Vec<(String, AzureReviewAction)>> {
        let db = self.db.lock().unwrap();
        let mut query =
            db.prepare("SELECT key,json FROM observations WHERE substr(key,1,13)='azure-action:'")?;
        let rows = query.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut actions = Vec::new();
        for row in rows {
            let (key, raw) = row?;
            let action: AzureReviewAction = serde_json::from_str(&raw)?;
            if action
                .snapshot
                .head_sha
                .eq_ignore_ascii_case(&event.head_sha)
                && azure_review_action_key(event, &action.snapshot, node, kind) == key
            {
                actions.push((key, action));
            }
        }
        Ok(actions)
    }

    pub(crate) fn claim_azure_review_action(
        &self,
        key: &str,
        action: &AzureReviewAction,
    ) -> Result<bool> {
        ensure!(
            action.state == AzureReviewActionState::Sending,
            "Invalid Azure review claim"
        );
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        if read(&tx, key)?.is_some_and(|previous| {
            previous.state != AzureReviewActionState::Rejected
                || previous.expected_thread_id.is_some()
                || previous.expected_comment_id.is_some()
                || !same_action(&previous, action)
        }) {
            return Ok(false);
        }
        tx.execute("INSERT INTO observations VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET json=excluded.json",params![key,serde_json::to_string(action)?])?;
        tx.commit()?;
        Ok(true)
    }

    pub(crate) fn save_azure_review_action(
        &self,
        key: &str,
        action: &AzureReviewAction,
    ) -> Result<()> {
        use AzureReviewActionState::*;
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let previous = read(&tx, key)?;
        ensure!(
            match &previous {
                None => matches!(action.state, Confirmed { .. } | Sending),
                Some(previous) =>
                    same_action(previous, action)
                        && match (&previous.state, &action.state) {
                            (Sending, Confirmed { .. } | Rejected)
                            | (Rejected, Confirmed { .. } | Sending) => true,
                            (old, new) => old == new,
                        },
            },
            "Invalid Azure review action transition"
        );
        if let Some(previous) = previous {
            // Recheck identity inside the transaction so a stale writer cannot
            // combine its partial receipt with a separately observed ID.
            ensure!(
                previous
                    .expected_thread_id
                    .is_none_or(|id| action.expected_thread_id == Some(id))
                    && previous
                        .expected_comment_id
                        .is_none_or(|id| action.expected_comment_id == Some(id)),
                "Azure review receipt conflicts with stored identity"
            );
        }
        ensure!(
            match action.state {
                Confirmed { .. } => action.agrees_with(&action.state),
                Sending => true,
                Rejected =>
                    action.expected_thread_id.is_none() && action.expected_comment_id.is_none(),
            },
            "Azure review receipt conflicts with confirmed identity"
        );
        tx.execute("INSERT INTO observations VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET json=excluded.json",params![key,serde_json::to_string(action)?])?;
        tx.commit()?;
        Ok(())
    }
}
