use super::store::Store;
use crate::{AzureIssueWorkspace, AzureSourceIdentity, Flow, Result, TriggerEvent};
use anyhow::{ensure, Context};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum AzureIssuePublicationState {
    Staged,
    BranchConfirmed,
    PrSending,
    PrConfirmed { number: u64 },
    Linked { number: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AzureIssuePublication {
    pub event_id: String,
    pub identity: AzureSourceIdentity,
    pub work_item_id: u64,
    pub source_id: String,
    pub node_id: String,
    #[serde(default)]
    pub flow: Option<Flow>,
    #[serde(default)]
    pub result: Option<serde_json::Value>,
    pub workspace: AzureIssueWorkspace,
    pub head_sha: String,
    pub bundle_sha256: String,
    pub title: String,
    pub description: String,
    pub state: AzureIssuePublicationState,
    #[serde(default)]
    pub pr_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_pr_number: Option<u64>,
}
pub(super) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS azure_issue_publications(event_id TEXT PRIMARY KEY,json TEXT NOT NULL,bundle BLOB)")?;
    Ok(())
}
pub(crate) fn read(db: &Connection, event: &TriggerEvent) -> Result<Option<AzureIssuePublication>> {
    let raw: Option<String> = db
        .query_row(
            "SELECT json FROM azure_issue_publications WHERE event_id=?1",
            [&event.event_id],
            |r| r.get(0),
        )
        .optional()?;
    let stage: Option<AzureIssuePublication> =
        raw.map(|raw| serde_json::from_str(&raw)).transpose()?;
    if let Some(stage) = &stage {
        ensure!(
            stage.event_id == event.event_id
                && Some(&stage.identity) == event.azure_devops.as_ref()
                && stage.work_item_id == event.number
                && Some(&stage.source_id) == event.origin_token_profile_id.as_ref(),
            "Azure publication identity mismatch"
        );
    }
    Ok(stage)
}
pub(super) fn purge_unowned(db: &Connection, event_id: &str) -> Result<()> {
    db.execute(
        "UPDATE azure_issue_publications
         SET bundle=NULL, json=json_set(json_remove(json,'$.flow','$.result'),'$.title','','$.description','')
         WHERE event_id=?1 AND NOT EXISTS(SELECT 1 FROM runs WHERE event_id=?1)",
        [event_id],
    )?;
    Ok(())
}

impl Store {
    pub(crate) fn azure_issue_publication(
        &self,
        event: &TriggerEvent,
    ) -> Result<Option<AzureIssuePublication>> {
        read(&self.db.lock().unwrap(), event)
    }
    pub(crate) fn stage_azure_issue_publication(
        &self,
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
        bundle: &[u8],
    ) -> Result<()> {
        ensure!(
            stage.bundle_sha256 == format!("{:x}", Sha256::digest(bundle)),
            "Azure bundle digest mismatch"
        );
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        ensure!(
            read(&tx, event)?.is_none(),
            "Azure publication already staged"
        );
        tx.execute(
            "INSERT INTO azure_issue_publications VALUES(?1,?2,?3)",
            params![event.event_id, serde_json::to_string(stage)?, bundle],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn azure_issue_bundle(&self, event: &TriggerEvent) -> Result<Vec<u8>> {
        let db = self.db.lock().unwrap();
        let stage = read(&db, event)?.context("Missing Azure publication stage")?;
        let bundle: Vec<u8> = db.query_row(
            "SELECT bundle FROM azure_issue_publications WHERE event_id=?1",
            [&event.event_id],
            |r| r.get(0),
        )?;
        ensure!(
            stage.bundle_sha256 == format!("{:x}", Sha256::digest(&bundle)),
            "Azure bundle digest mismatch"
        );
        Ok(bundle)
    }
    pub(crate) fn save_azure_issue_publication(
        &self,
        event: &TriggerEvent,
        stage: &AzureIssuePublication,
    ) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let previous = read(&tx, event)?.context("Missing Azure publication stage")?;
        ensure!(
            previous.head_sha == stage.head_sha && previous.bundle_sha256 == stage.bundle_sha256,
            "Azure publication snapshot changed"
        );
        use AzureIssuePublicationState::*;
        ensure!(
            match (&previous.state, &stage.state) {
                (Staged, BranchConfirmed)
                | (BranchConfirmed, PrSending)
                | (PrSending, BranchConfirmed)
                | (PrSending, PrConfirmed { .. })
                | (BranchConfirmed, PrConfirmed { .. }) => true,
                (PrConfirmed { number: old }, Linked { number: new }) => old == new,
                (old, new) => old == new,
            },
            "Invalid Azure publication state transition"
        );
        let mut stage = stage.clone();
        ensure!(
            previous
                .expected_pr_number
                .zip(stage.expected_pr_number)
                .is_none_or(|(old, new)| old == new),
            "Azure PR receipt conflicts with stored identity"
        );
        stage.expected_pr_number = previous.expected_pr_number.or(stage.expected_pr_number);
        ensure!(
            match stage.state {
                PrSending => stage.expected_pr_number.is_none_or(|id| id > 0),
                PrConfirmed { number } | Linked { number } =>
                    number > 0 && stage.expected_pr_number.is_none_or(|id| id == number),
                Staged | BranchConfirmed => stage.expected_pr_number.is_none(),
            },
            "Azure PR receipt conflicts with stored identity"
        );
        tx.execute("UPDATE azure_issue_publications SET json=?2,bundle=CASE WHEN ?3 THEN NULL ELSE bundle END WHERE event_id=?1",params![event.event_id,serde_json::to_string(&stage)?,matches!(stage.state,AzureIssuePublicationState::Linked{..})])?;
        tx.commit()?;
        Ok(())
    }
}
