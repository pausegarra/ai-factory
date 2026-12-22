use super::store::Store;
use crate::{AzureRateKey, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const PREFIX: &str = "azure-rate-limit:";

#[derive(Serialize, Deserialize)]
struct Deadline {
    resume_at: DateTime<Utc>,
}

fn key(rate: &AzureRateKey) -> String {
    format!("{PREFIX}{}:{}", rate.organization, rate.actor_id)
}

fn read(db: &Connection, key: &str) -> Result<Option<DateTime<Utc>>> {
    let raw: Option<String> = db
        .query_row("SELECT json FROM observations WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw
        .map(|raw| serde_json::from_str::<Deadline>(&raw).map(|d| d.resume_at))
        .transpose()?)
}

impl Store {
    pub fn azure_rate_deadline(&self, rate: &AzureRateKey) -> Result<Option<DateTime<Utc>>> {
        read(&self.db.lock().unwrap(), &key(rate))
    }

    pub fn extend_azure_rate_deadline(
        &self,
        rate: &AzureRateKey,
        resume_at: DateTime<Utc>,
    ) -> Result<DateTime<Utc>> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let key = key(rate);
        let resume_at = read(&tx, &key)?.map_or(resume_at, |previous| previous.max(resume_at));
        tx.execute("INSERT INTO observations VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET json=excluded.json", rusqlite::params![key, serde_json::to_string(&Deadline { resume_at })?])?;
        tx.commit()?;
        Ok(resume_at)
    }

    pub fn prune_expired_azure_rate_deadlines(&self, at: DateTime<Utc>) -> Result<usize> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let expired = {
            let mut query =
                tx.prepare("SELECT key,json FROM observations WHERE substr(key,1,length(?1))=?1")?;
            let rows = query.query_map([PREFIX], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            let mut expired = Vec::new();
            for row in rows {
                let (key, raw) = row?;
                if serde_json::from_str::<Deadline>(&raw)
                    .is_ok_and(|deadline| deadline.resume_at <= at)
                {
                    expired.push(key);
                }
            }
            expired
        };
        for key in &expired {
            tx.execute("DELETE FROM observations WHERE key=?1", [key])?;
        }
        tx.commit()?;
        Ok(expired.len())
    }
}
