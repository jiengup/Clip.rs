use crate::import::{Staged, TRANSFER_BUFFER};
use crate::sqlite::{self, Database, Value};
use crate::{Error, ImportItem, Kind, Result, Source};
use serde::Serialize;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};
use std::ffi::CStr;
use std::fs::File;
use std::io::Write;
use std::path::Path;

pub(super) mod maintenance;
pub(super) mod snippets;

const SCHEMA_VERSION: i64 = 8;
const REMOVE_CLOUD: &str = "
DROP TRIGGER IF EXISTS cloud_clip_insert;
DROP TRIGGER IF EXISTS cloud_clip_update;
DROP TRIGGER IF EXISTS cloud_clip_delete;
DROP TRIGGER IF EXISTS cloud_snippet_insert;
DROP TRIGGER IF EXISTS cloud_snippet_update;
DROP TRIGGER IF EXISTS cloud_snippet_delete;
DROP TRIGGER IF EXISTS cloud_collection_insert;
DROP TRIGGER IF EXISTS cloud_collection_update;
DROP TRIGGER IF EXISTS cloud_collection_delete;
DROP TRIGGER IF EXISTS cloud_membership_INSERT;
DROP TRIGGER IF EXISTS cloud_membership_UPDATE;
DROP TRIGGER IF EXISTS cloud_membership_DELETE;
DROP TABLE IF EXISTS cloud_entity;
DROP TABLE IF EXISTS cloud_state;
";
const THUMBNAIL_UTI: &str = "public.jpeg";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS metadata (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version INTEGER NOT NULL DEFAULT 0,
    epoch INTEGER NOT NULL DEFAULT 0,
    keyboard_capture INTEGER NOT NULL DEFAULT 0,
    app_capture INTEGER NOT NULL DEFAULT 0,
    last_automatic BLOB
);
INSERT OR IGNORE INTO metadata (id) VALUES (1);

CREATE TABLE IF NOT EXISTS clip_payload (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('text', 'image')),
    fingerprint BLOB NOT NULL UNIQUE,
    uti TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    preview TEXT NOT NULL,
    search_text TEXT,
    text_body TEXT,
    width INTEGER,
    height INTEGER
);
CREATE TABLE IF NOT EXISTS clip_image (
    payload_id INTEGER PRIMARY KEY REFERENCES clip_payload(id) ON DELETE CASCADE,
    original_blob BLOB NOT NULL,
    thumbnail_blob BLOB
);

CREATE TABLE IF NOT EXISTS clip_event (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    payload_id INTEGER NOT NULL REFERENCES clip_payload(id),
    saved_at INTEGER NOT NULL,
    source TEXT NOT NULL,
    batch_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    UNIQUE (batch_id, ordinal)
);
CREATE INDEX IF NOT EXISTS clip_event_payload ON clip_event (payload_id);

";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct State {
    version: i64,
    epoch: i64,
    keyboard_capture: bool,
    app_capture: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    id: i64,
    kind: String,
    saved_at: i64,
    size_bytes: i64,
    preview: String,
    uti: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

impl Entry {
    fn read(row: &sqlite::Statement<'_>) -> Self {
        let kind = row.text(1).expect("entry kind");
        let image = kind == "image";
        Self {
            id: row.integer(0),
            kind,
            saved_at: row.integer(2),
            size_bytes: row.integer(3),
            preview: row.text(4).expect("entry preview"),
            uti: row.text(5).expect("entry UTI"),
            width: image.then(|| row.integer(6)),
            height: image.then(|| row.integer(7)),
            text: row.text(8),
            title: row.text(9),
        }
    }
}

pub(super) struct History(Database);

impl History {
    pub(super) fn open(path: &CStr, read_only: bool) -> Result<Self> {
        let history = Self(Database::open(path, read_only)?);
        let version = history.schema_version()?;
        match (version, read_only) {
            (SCHEMA_VERSION, _) => {}
            (0..=7, false) => {
                history.0.exec("PRAGMA journal_mode = WAL;")?;
                history.transaction("BEGIN IMMEDIATE", || {
                    let version = history.schema_version()?;
                    if version < 5 {
                        history.0.exec(SCHEMA)?;
                        history.0.exec(snippets::SCHEMA)?;
                        history.0.exec(maintenance::SCHEMA)?;
                        history.0.exec("ALTER TABLE snippet_collection ADD COLUMN icon TEXT NOT NULL DEFAULT 'folder';")?;
                    }
                    if version < 7 {
                        history.0.exec("ALTER TABLE clip_event ADD COLUMN title TEXT;
                                        ALTER TABLE clip_event ADD COLUMN search_title TEXT;")?;
                        history.0.exec(snippets::ATTACHMENTS_SCHEMA)?;
                    }
                    history.0.exec(REMOVE_CLOUD)?;
                    history.0.exec("PRAGMA user_version = 8")?;
                    Ok(())
                })?;
            }
            _ => return Err(Error::new("notReady", "history schema unavailable")),
        }
        if !read_only {
            history.0.keep_wal_for_readers()?;
        }
        Ok(history)
    }

    fn schema_version(&self) -> Result<i64> {
        let mut row = self.0.prepare("PRAGMA user_version", &[])?;
        row.step()?;
        Ok(row.integer(0))
    }

    fn transaction<T>(&self, begin: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
        self.0.exec(begin)?;
        let result = work().and_then(|value| {
            self.0.exec("COMMIT")?;
            Ok(value)
        });
        if result.is_err() {
            let _ = self.0.exec("ROLLBACK");
        }
        result
    }

    pub(super) fn state(&self) -> Result<State> {
        let mut row = self.0.prepare(
            "SELECT version, epoch, keyboard_capture, app_capture FROM metadata WHERE id = 1",
            &[],
        )?;
        row.step()?;
        Ok(State {
            version: row.integer(0),
            epoch: row.integer(1),
            keyboard_capture: row.integer(2) != 0,
            app_capture: row.integer(3) != 0,
        })
    }

    pub(super) fn list(
        &self,
        kind: Option<Kind>,
        query: Option<String>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Json> {
        let limit = limit.clamp(1, 100);
        let query = query.unwrap_or_default().to_lowercase();
        self.transaction("BEGIN", || {
            let mut rows = self.0.prepare(
                "SELECT e.id, p.kind, e.saved_at, p.size_bytes, p.preview, p.uti, p.width, p.height, NULL, e.title
                 FROM clip_event e JOIN clip_payload p ON p.id = e.payload_id
                 WHERE (?1 IS NULL OR p.kind = ?1)
                   AND (?2 IS NULL OR (e.saved_at, e.id) < (SELECT saved_at, id FROM clip_event WHERE id = ?2))
                   AND (?3 = '' OR instr(p.search_text, ?3) > 0 OR instr(e.search_title, ?3) > 0)
                 ORDER BY e.saved_at DESC, e.id DESC LIMIT ?4",
                &[kind.map_or(Value::Null, |kind| Value::Text(kind.name())), before.map_or(Value::Null, Value::Integer),
                  Value::Text(&query), Value::Integer(limit as i64 + 1)],
            )?;
            let mut entries = Vec::new();
            while rows.step()? { entries.push(Entry::read(&rows)); }
            let next = if entries.len() > limit {
                entries.pop();
                entries.last().map(|entry| entry.id)
            } else { None };
            Ok(json!({ "items": entries, "nextCursor": next, "version": self.state()?.version }))
        })
    }

    pub(super) fn detail(&self, id: i64) -> Result<Entry> {
        let mut row = self.0.prepare(
            "SELECT e.id, p.kind, e.saved_at, p.size_bytes, p.preview, p.uti, p.width, p.height, p.text_body, e.title
             FROM clip_event e JOIN clip_payload p ON p.id = e.payload_id WHERE e.id = ?1",
            &[Value::Integer(id)],
        )?;
        if row.step()? {
            Ok(Entry::read(&row))
        } else {
            Err(Error::new("notFound", "history entry no longer exists"))
        }
    }

    pub(super) fn output_image(
        &self,
        id: i64,
        path: &Path,
        thumbnail: bool,
        max_bytes: Option<usize>,
    ) -> Result<Json> {
        let mut row = self.0.prepare(
            "SELECT p.id, p.uti, i.thumbnail_blob IS NOT NULL
             FROM clip_event e JOIN clip_payload p ON p.id = e.payload_id
             JOIN clip_image i ON i.payload_id = p.id WHERE e.id = ?1",
            &[Value::Integer(id)],
        )?;
        if !row.step()? || (thumbnail && row.integer(2) == 0) {
            return Err(Error::new("notFound", "requested image is unavailable"));
        }
        let uti = row.text(1).expect("image UTI");
        self.write_image(
            c"clip_image",
            row.integer(0),
            path,
            thumbnail,
            &uti,
            max_bytes,
        )
    }

    fn write_image(
        &self,
        table: &CStr,
        id: i64,
        path: &Path,
        thumbnail: bool,
        uti: &str,
        max_bytes: Option<usize>,
    ) -> Result<Json> {
        let column = if thumbnail {
            c"thumbnail_blob"
        } else {
            c"original_blob"
        };
        let blob = self.0.blob(table, column, id, false)?;
        let length = blob.len();
        if max_bytes.is_some_and(|maximum| length > maximum) {
            return Err(Error::new(
                "tooLarge",
                "image is too large for the keyboard",
            ));
        }
        let uti = if thumbnail { THUMBNAIL_UTI } else { uti };
        let mut file = File::create(path)?;
        let mut buffer = vec![0; TRANSFER_BUFFER];
        for offset in (0..length).step_by(buffer.len()) {
            let count = (length - offset).min(buffer.len());
            blob.read(offset, &mut buffer[..count])?;
            file.write_all(&buffer[..count])?;
        }
        Ok(json!({ "uti": uti, "sizeBytes": length }))
    }

    pub(super) fn save(
        &self,
        batch_id: &str,
        epoch: i64,
        source: Source,
        automatic: bool,
        deduplicate_latest: bool,
        items: Vec<ImportItem>,
    ) -> Result<Json> {
        let mut items = items
            .into_iter()
            .map(Staged::new)
            .collect::<Result<Vec<_>>>()?;
        items.sort_by_key(|item| item.ordinal);
        let fingerprint = {
            let mut hash = Sha256::new();
            for item in &items {
                hash.update(item.hash);
            }
            hash.finalize()
        };
        self.transaction("BEGIN IMMEDIATE", || {
            let state = self.state()?;
            if state.epoch != epoch {
                return Err(Error::new("cleared", "history was cleared during import"));
            }
            if items.is_empty() {
                return Ok(json!({ "saved": 0, "version": state.version }));
            }
            if deduplicate_latest && self.latest_matches_import(batch_id, &items)? {
                return Ok(json!({ "saved": 0, "version": state.version }));
            }
            if automatic {
                let mut row = self.0.prepare("SELECT last_automatic FROM metadata WHERE id = 1", &[])?;
                row.step()?;
                if row.bytes(0) == fingerprint.as_slice() {
                    return Ok(json!({ "saved": 0, "version": state.version }));
                }
            }

            let saved_at = maintenance::unix_now();
            let mut saved = 0;
            for item in &mut items {
                let exists = {
                    let mut row = self.0.prepare(
                        "SELECT 1 FROM clip_event WHERE batch_id = ?1 AND ordinal = ?2",
                        &[Value::Text(batch_id), Value::Integer(item.ordinal)],
                    )?;
                    row.step()?
                };
                if exists { continue; }
                let payload = item.save_payload(&self.0)?;
                self.0.run(
                    "INSERT INTO clip_event (payload_id, saved_at, source, batch_id, ordinal) VALUES (?1, ?2, ?3, ?4, ?5)",
                    &[Value::Integer(payload), Value::Integer(saved_at), Value::Text(source.name()), Value::Text(batch_id), Value::Integer(item.ordinal)],
                )?;
                saved += 1;
            }
            if automatic {
                self.0.run("UPDATE metadata SET last_automatic = ?1 WHERE id = 1", &[Value::Blob(fingerprint.as_slice())])?;
            }
            let pruned = self.prune_history(saved_at)?;
            if saved > 0 || pruned { self.bump_version()?; }
            Ok(json!({ "saved": saved, "version": self.state()?.version }))
        })
    }

    fn latest_matches_import(&self, batch_id: &str, items: &[Staged]) -> Result<bool> {
        let mut latest = self.0.prepare(
            "SELECT p.fingerprint FROM clip_event e JOIN clip_payload p ON p.id = e.payload_id
             WHERE NOT EXISTS (SELECT 1 FROM clip_event WHERE batch_id = ?2)
             ORDER BY e.saved_at DESC, e.id DESC LIMIT ?1",
            &[Value::Integer(items.len() as i64), Value::Text(batch_id)],
        )?;
        // Time and ID order put the final pasted item first in the history.
        // A partially written batch still uses ordinal-based retries.
        for item in items.iter().rev() {
            if !latest.step()? || latest.bytes(0) != item.hash {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn bump_version(&self) -> Result<()> {
        Ok(self
            .0
            .exec("UPDATE metadata SET version = version + 1 WHERE id = 1")?)
    }

    pub(super) fn edit_clip(&self, id: i64, title: &str, text: Option<String>) -> Result<Json> {
        let title = Some(title.trim()).filter(|title| !title.is_empty());
        let search_title = title.map(str::to_lowercase);
        self.transaction("BEGIN IMMEDIATE", || {
            let (payload, kind) = {
                let mut row = self.0.prepare(
                    "SELECT p.id, p.kind FROM clip_event e
                     JOIN clip_payload p ON p.id = e.payload_id WHERE e.id = ?1",
                    &[Value::Integer(id)],
                )?;
                if !row.step()? {
                    return Err(Error::new("notFound", "history entry no longer exists"));
                }
                (row.integer(0), row.text(1).expect("entry kind"))
            };
            let edited_payload = match text {
                Some(_) if kind == "image" => {
                    return Err(Error::new("invalidRequest", "image entries have no text to edit"));
                }
                Some(text) if text.trim().is_empty() => {
                    return Err(Error::new("emptyClip", "history text is required"));
                }
                Some(text) => Staged::new(ImportItem::Text { ordinal: 0, text })?
                    .save_payload(&self.0)?,
                None => payload,
            };
            self.0.run(
                "UPDATE clip_event SET payload_id = ?1, title = ?2, search_title = ?3 WHERE id = ?4",
                &[
                    Value::Integer(edited_payload),
                    title.map_or(Value::Null, Value::Text),
                    search_title.as_deref().map_or(Value::Null, Value::Text),
                    Value::Integer(id),
                ],
            )?;
            if edited_payload != payload {
                self.remove_unused_payload(payload)?;
            }
            self.bump_version()?;
            Ok(json!({"version": self.state()?.version}))
        })
    }

    fn remove_unused_payload(&self, id: i64) -> Result<()> {
        Ok(self.0.run(
            "DELETE FROM clip_payload WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM clip_event WHERE payload_id = ?1)",
            &[Value::Integer(id)],
        )?)
    }

    pub(super) fn delete(&self, id: i64) -> Result<State> {
        self.transaction("BEGIN IMMEDIATE", || {
            let payload = {
                let mut row = self.0.prepare(
                    "SELECT payload_id FROM clip_event WHERE id = ?1",
                    &[Value::Integer(id)],
                )?;
                row.step()?.then(|| row.integer(0))
            };
            if let Some(payload) = payload {
                self.0.run(
                    "DELETE FROM clip_event WHERE id = ?1",
                    &[Value::Integer(id)],
                )?;
                self.remove_unused_payload(payload)?;
                self.bump_version()?;
            }
            self.state()
        })
    }

    pub(super) fn clear(&self) -> Result<State> {
        self.transaction("BEGIN IMMEDIATE", || {
            self.0.exec(
                "DELETE FROM clip_event;
                 DELETE FROM clip_payload;
                 UPDATE metadata SET epoch = epoch + 1, version = version + 1, last_automatic = NULL WHERE id = 1;",
            )?;
            self.state()
        })
    }

    pub(super) fn settings(
        &self,
        keyboard_capture: Option<bool>,
        app_capture: Option<bool>,
    ) -> Result<State> {
        self.transaction("BEGIN IMMEDIATE", || {
            self.0.run(
                "UPDATE metadata SET keyboard_capture = coalesce(?1, keyboard_capture), app_capture = coalesce(?2, app_capture)
                 WHERE id = 1",
                &[keyboard_capture.map_or(Value::Null, |value| Value::Integer(value.into())),
                  app_capture.map_or(Value::Null, |value| Value::Integer(value.into()))],
            )?;
            self.state()
        })
    }
}
