use super::{History, State, Value};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400;
pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history_retention (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    max_records INTEGER,
    max_days INTEGER
);
INSERT OR IGNORE INTO history_retention (id, max_records) VALUES (1, 500);
CREATE INDEX IF NOT EXISTS clip_event_saved_at ON clip_event(saved_at);";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Scope {
    All,
    Day,
    Week,
    Month,
    Year,
}

impl Scope {
    const ALL: [Self; 5] = [Self::All, Self::Day, Self::Week, Self::Month, Self::Year];

    fn cutoff(self, now: i64) -> Option<i64> {
        match self {
            Self::All => None,
            Self::Day => Some(now - DAY),
            Self::Week => Some(now - 7 * DAY),
            Self::Month => Some(now - 30 * DAY),
            Self::Year => Some(now - 365 * DAY),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Retention {
    max_records: Option<i64>,
    max_days: Option<i64>,
}

pub(super) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

impl History {
    fn retention(&self) -> Result<Retention> {
        let mut row = self.0.prepare(
            "SELECT max_records, max_days FROM history_retention WHERE id = 1",
            &[],
        )?;
        row.step()?;
        Ok(Retention {
            max_records: Some(row.integer(0)).filter(|value| *value > 0),
            max_days: Some(row.integer(1)).filter(|value| *value > 0),
        })
    }

    pub(crate) fn history_management(&self) -> Result<Json> {
        self.transaction("BEGIN", || {
            let now = unix_now();
            let mut stats = Vec::new();
            for scope in Scope::ALL {
                let cutoff = scope.cutoff(now).map_or(Value::Null, Value::Integer);
                let mut row = self.0.prepare(
                    "WITH selected AS (
                         SELECT payload_id, count(*) AS records,
                                sum(coalesce(length(CAST(title AS BLOB)), 0)) AS title_bytes
                         FROM clip_event
                         WHERE ?1 IS NULL OR saved_at <= ?1 GROUP BY payload_id
                     )
                     SELECT coalesce(sum(selected.records), 0),
                            coalesce(sum(p.size_bytes + coalesce(length(i.thumbnail_blob), 0) + selected.title_bytes), 0)
                     FROM selected JOIN clip_payload p ON p.id = selected.payload_id
                     LEFT JOIN clip_image i ON i.payload_id = p.id",
                    &[cutoff],
                )?;
                row.step()?;
                stats.push(
                    json!({"scope": scope, "count": row.integer(0), "bytes": row.integer(1)}),
                );
            }
            Ok(json!({"retention": self.retention()?, "stats": stats}))
        })
    }

    pub(crate) fn set_retention(
        &self,
        max_records: Option<i64>,
        max_days: Option<i64>,
    ) -> Result<State> {
        if max_records.is_some_and(|value| value < 1)
            || max_days.is_some_and(|value| value < 1 || value.checked_mul(DAY).is_none())
        {
            return Err(Error::new(
                "invalidRetention",
                "retention limits must be positive integers",
            ));
        }
        self.transaction("BEGIN IMMEDIATE", || {
            self.0.run(
                "UPDATE history_retention SET max_records = ?1, max_days = ?2 WHERE id = 1",
                &[
                    max_records.map_or(Value::Null, Value::Integer),
                    max_days.map_or(Value::Null, Value::Integer),
                ],
            )?;
            if self.prune_history(unix_now())? {
                self.bump_version()?;
            }
            self.state()
        })
    }

    pub(crate) fn maintain_history(&self) -> Result<State> {
        let policy = self.retention()?;
        if policy.max_records.is_none() && policy.max_days.is_none() {
            return self.state();
        }
        self.transaction("BEGIN IMMEDIATE", || {
            if self.prune_history(unix_now())? {
                self.bump_version()?;
            }
            self.state()
        })
    }

    pub(super) fn prune_history(&self, now: i64) -> Result<bool> {
        let policy = self.retention()?;
        let mut deleted = false;
        if let Some(days) = policy.max_days {
            self.0.run(
                "DELETE FROM clip_event WHERE saved_at <= ?1",
                &[Value::Integer(now.saturating_sub(days * DAY))],
            )?;
            deleted = self.did_delete()?;
        }
        if let Some(limit) = policy.max_records {
            self.0.run(
                "DELETE FROM clip_event WHERE id IN (
                    SELECT id FROM clip_event ORDER BY saved_at DESC, id DESC LIMIT -1 OFFSET ?1
                 )",
                &[Value::Integer(limit)],
            )?;
            deleted |= self.did_delete()?;
        }
        if deleted {
            self.remove_unused_payloads()?;
        }
        Ok(deleted)
    }

    pub(crate) fn clean_history(&self, scope: Scope) -> Result<State> {
        if matches!(scope, Scope::All) {
            let state = self.clear()?;
            self.compact_history();
            return Ok(state);
        }
        let state = self.transaction("BEGIN IMMEDIATE", || {
            let cutoff = scope.cutoff(unix_now()).expect("age scope");
            self.0.run(
                "DELETE FROM clip_event WHERE saved_at <= ?1",
                &[Value::Integer(cutoff)],
            )?;
            if self.did_delete()? {
                self.remove_unused_payloads()?;
                self.bump_version()?;
            }
            self.state()
        })?;
        self.compact_history();
        Ok(state)
    }

    fn did_delete(&self) -> Result<bool> {
        let mut row = self.0.prepare("SELECT changes()", &[])?;
        row.step()?;
        Ok(row.integer(0) > 0)
    }

    fn remove_unused_payloads(&self) -> Result<()> {
        Ok(self.0.exec(
            "DELETE FROM clip_payload WHERE NOT EXISTS (
                SELECT 1 FROM clip_event WHERE payload_id = clip_payload.id
             )",
        )?)
    }

    pub(crate) fn compact_history(&self) {
        // Rows are already deleted. SQLite can reuse free pages if active readers prevent compaction.
        if self.0.exec("VACUUM;").is_ok() {
            let _ = self.0.exec("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }
}
