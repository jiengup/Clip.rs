use super::{History, Value};
use crate::{Error, Result};
use serde_json::{Value as Json, json};
use std::path::Path;

const NOW: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";
const REVISION: &str =
    "printf('%020d', (SELECT clock FROM cloud_state WHERE id = 1)) || lower(hex(randomblob(8)))";
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS cloud_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device TEXT NOT NULL,
    generation INTEGER NOT NULL DEFAULT 0,
    format INTEGER NOT NULL DEFAULT 1,
    clock INTEGER NOT NULL DEFAULT 0,
    applying INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO cloud_state (id, device) VALUES (1, lower(hex(randomblob(16))));
CREATE TABLE IF NOT EXISTS cloud_entity (
    key TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    local_id INTEGER,
    revision TEXT NOT NULL,
    parent TEXT,
    UNIQUE (kind, local_id)
);";

pub(super) fn install(history: &History) -> Result<()> {
    history.0.exec(SCHEMA)?;
    history.0.exec(&format!(
        "UPDATE cloud_state SET clock = max(clock, {NOW}) WHERE id = 1;"
    ))?;
    let tick = format!(
        "UPDATE cloud_state SET generation = generation + 1, clock = max(clock + 1, {NOW}) WHERE id = 1;"
    );
    let triggers_enabled = "(SELECT applying FROM cloud_state WHERE id = 1) = 0";
    for (table, kind) in [
        ("clip_event", "clip"),
        ("snippet", "snippet"),
        ("snippet_collection", "collection"),
    ] {
        history.0.exec(&format!(
            "INSERT OR IGNORE INTO cloud_entity (key, kind, local_id, revision)
                SELECT lower(hex(randomblob(16))), '{kind}', id, {REVISION} FROM {table};
             CREATE TRIGGER IF NOT EXISTS cloud_{kind}_insert AFTER INSERT ON {table}
               WHEN {triggers_enabled}
             BEGIN
                {tick}
                INSERT INTO cloud_entity (key, kind, local_id, revision)
                    VALUES (lower(hex(randomblob(16))), '{kind}', new.id, {REVISION});
             END;
             CREATE TRIGGER IF NOT EXISTS cloud_{kind}_delete AFTER DELETE ON {table}
               WHEN {triggers_enabled}
             BEGIN
                {tick}
                UPDATE cloud_entity SET local_id = NULL, revision = {REVISION}, parent = NULL
                    WHERE kind = '{kind}' AND local_id = old.id;
             END;"
        ))?;
        history.0.exec(&format!(
            "CREATE TRIGGER IF NOT EXISTS cloud_{kind}_update AFTER UPDATE ON {table}
               WHEN {triggers_enabled}
             BEGIN
                {tick}
                UPDATE cloud_entity SET revision = {REVISION} WHERE kind = '{kind}' AND local_id = new.id;
             END;"
        ))?;
    }
    for (event, key, parent) in [
        (
            "INSERT",
            "new.snippet_id",
            "(SELECT key FROM cloud_entity WHERE kind = 'collection' AND local_id = new.collection_id)",
        ),
        (
            "UPDATE",
            "new.snippet_id",
            "(SELECT key FROM cloud_entity WHERE kind = 'collection' AND local_id = new.collection_id)",
        ),
        ("DELETE", "old.snippet_id", "NULL"),
    ] {
        history.0.exec(&format!(
            "CREATE TRIGGER IF NOT EXISTS cloud_membership_{event} AFTER {event} ON snippet_membership
               WHEN {triggers_enabled}
             BEGIN
                {tick}
                UPDATE cloud_entity SET revision = {REVISION}, parent = {parent}
                    WHERE kind = 'snippet' AND local_id = {key};
             END;"
        ))?;
    }
    history.0.exec(
        "UPDATE cloud_entity SET parent = (
            SELECT c.key FROM snippet_membership m JOIN cloud_entity c
              ON c.kind = 'collection' AND c.local_id = m.collection_id
            WHERE m.snippet_id = cloud_entity.local_id
         ) WHERE kind = 'snippet' AND local_id IS NOT NULL;",
    )?;
    Ok(())
}

struct Entity {
    key: String,
    kind: String,
    revision: String,
    remote_id: i64,
    local_id: i64,
    parent: Option<String>,
}

impl History {
    pub(crate) fn cloud_state(&self) -> Result<Json> {
        let mut row = self.0.prepare(
            "SELECT device, generation FROM cloud_state WHERE id = 1",
            &[],
        )?;
        row.step()?;
        Ok(json!({"device": row.text(0), "generation": row.integer(1)}))
    }

    pub(crate) fn export_cloud(&self, path: &Path) -> Result<Json> {
        let state = self.cloud_state()?;
        // Produces a standalone, transactionally consistent file, without the live WAL.
        self.0.run(
            "VACUUM INTO ?1",
            &[Value::Text(path.to_str().ok_or_else(invalid_archive)?)],
        )?;
        Ok(state)
    }

    pub(crate) fn merge_cloud(&self, path: &Path) -> Result<StateChange> {
        let path = path.to_str().ok_or_else(invalid_archive)?;
        self.0
            .run("ATTACH DATABASE ?1 AS incoming", &[Value::Text(path)])?;
        let result = self.transaction("BEGIN IMMEDIATE", || {
            let mut schema = self
                .0
                .prepare("SELECT format FROM incoming.cloud_state WHERE id = 1", &[])?;
            if !schema.step()? || schema.integer(0) != 1 {
                return Err(invalid_archive());
            }
            drop(schema);
            let has_edits = {
                let mut schema = self.0.prepare("PRAGMA incoming.user_version", &[])?;
                schema.step()?;
                schema.integer(0) >= 7
            };
            let entities = self.remote_entities()?;
            if entities.is_empty() {
                return Ok(StateChange {
                    version: self.state()?.version,
                });
            }
            self.0.exec(
                "UPDATE cloud_state SET applying = 1, clock = max(clock, coalesce((
                    SELECT MAX(CAST(substr(revision, 1, 20) AS INTEGER)) FROM incoming.cloud_entity
                 ), 0)) WHERE id = 1;",
            )?;
            for entry in entities {
                self.apply_entity(entry, has_edits)?;
            }
            self.0.exec(
                "DELETE FROM snippet_membership WHERE EXISTS (
                    SELECT 1 FROM cloud_entity s
                    WHERE s.kind = 'snippet' AND s.local_id = snippet_membership.snippet_id
                      AND s.parent IS NULL
                 );
                 INSERT INTO snippet_membership (snippet_id, collection_id)
                    SELECT s.local_id, c.local_id FROM cloud_entity s
                    JOIN cloud_entity c ON c.key = s.parent AND c.kind = 'collection'
                    WHERE s.kind = 'snippet' AND s.local_id IS NOT NULL AND c.local_id IS NOT NULL
                    ON CONFLICT(snippet_id) DO UPDATE SET collection_id = excluded.collection_id;
                 UPDATE cloud_state SET applying = 0 WHERE id = 1;",
            )?;
            self.prune_history(super::maintenance::unix_now())?;
            self.bump_version()?;
            Ok(StateChange {
                version: self.state()?.version,
            })
        });
        let detach = self.0.exec("DETACH DATABASE incoming");
        result.and_then(|change| {
            detach?;
            Ok(change)
        })
    }

    fn remote_entities(&self) -> Result<Vec<Entity>> {
        let mut rows = self.0.prepare(
            "SELECT r.key, r.kind, r.revision, r.local_id, l.local_id, r.parent
             FROM incoming.cloud_entity r LEFT JOIN cloud_entity l ON l.key = r.key
             WHERE l.key IS NULL OR r.revision > l.revision
             ORDER BY CASE r.kind WHEN 'collection' THEN 0 WHEN 'snippet' THEN 1 ELSE 2 END, r.local_id",
            &[],
        )?;
        let mut result = Vec::new();
        while rows.step()? {
            result.push(Entity {
                key: rows.text(0).ok_or_else(invalid_archive)?,
                kind: rows.text(1).ok_or_else(invalid_archive)?,
                revision: rows.text(2).ok_or_else(invalid_archive)?,
                remote_id: rows.integer(3),
                local_id: rows.integer(4),
                parent: rows.text(5),
            });
        }
        Ok(result)
    }

    fn apply_entity(&self, entity: Entity, has_edits: bool) -> Result<()> {
        let local_id = match (entity.kind.as_str(), entity.remote_id == 0) {
            ("collection", true) => self.delete_cloud_row("snippet_collection", entity.local_id)?,
            ("snippet", true) => self.delete_cloud_row("snippet", entity.local_id)?,
            ("clip", true) => {
                self.delete_cloud_row("clip_event", entity.local_id)?;
                self.0.exec(
                    "DELETE FROM clip_payload WHERE NOT EXISTS (
                    SELECT 1 FROM clip_event WHERE payload_id = clip_payload.id
                );",
                )?;
                0
            }
            ("collection", false) => self.merge_collection(&entity)?,
            ("snippet", false) => self.merge_snippet(&entity, has_edits)?,
            ("clip", false) => self.merge_clip(&entity, has_edits)?,
            _ => return Err(invalid_archive()),
        };
        self.0.run(
            "INSERT INTO cloud_entity (key, kind, local_id, revision, parent) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(key) DO UPDATE SET local_id = excluded.local_id,
                revision = excluded.revision, parent = excluded.parent",
            &[Value::Text(&entity.key), Value::Text(&entity.kind),
              if local_id == 0 { Value::Null } else { Value::Integer(local_id) },
              Value::Text(&entity.revision), entity.parent.as_deref().map_or(Value::Null, Value::Text)],
        )?;
        Ok(())
    }

    fn delete_cloud_row(&self, table: &str, id: i64) -> Result<i64> {
        self.0.run(
            &format!("DELETE FROM {table} WHERE id = ?1"),
            &[Value::Integer(id)],
        )?;
        Ok(0)
    }

    fn merge_collection(&self, entity: &Entity) -> Result<i64> {
        let mut row = self.0.prepare(
            "SELECT name, icon FROM incoming.snippet_collection WHERE id = ?1",
            &[Value::Integer(entity.remote_id)],
        )?;
        if !row.step()? {
            return Err(invalid_archive());
        }
        let name = row.text(0).ok_or_else(invalid_archive)?;
        let icon = row.text(1).ok_or_else(invalid_archive)?;
        drop(row);
        let mut unique = name.clone();
        let mut index = 2;
        loop {
            let mut collision = self.0.prepare(
                "SELECT 1 FROM snippet_collection WHERE name = ?1 AND id <> ?2",
                &[Value::Text(&unique), Value::Integer(entity.local_id)],
            )?;
            if !collision.step()? {
                break;
            }
            unique = format!("{name} ({index})");
            index += 1;
        }
        if entity.local_id == 0 {
            self.0.run(
                "INSERT INTO snippet_collection (name, icon) VALUES (?1, ?2)",
                &[Value::Text(&unique), Value::Text(&icon)],
            )?;
            Ok(self.0.last_id())
        } else {
            self.0.run(
                "UPDATE snippet_collection SET name = ?1, icon = ?2 WHERE id = ?3",
                &[
                    Value::Text(&unique),
                    Value::Text(&icon),
                    Value::Integer(entity.local_id),
                ],
            )?;
            Ok(entity.local_id)
        }
    }

    fn merge_snippet(&self, entity: &Entity, has_edits: bool) -> Result<i64> {
        let mut row = self.0.prepare(
            "SELECT title, body FROM incoming.snippet WHERE id = ?1",
            &[Value::Integer(entity.remote_id)],
        )?;
        if !row.step()? {
            return Err(invalid_archive());
        }
        let title = row.text(0).ok_or_else(invalid_archive)?;
        let body = row.text(1).ok_or_else(invalid_archive)?;
        drop(row);
        let id = if entity.local_id == 0 {
            self.0.run(
                "INSERT INTO snippet (title, body) VALUES (?1, ?2)",
                &[Value::Text(&title), Value::Text(&body)],
            )?;
            self.0.last_id()
        } else {
            self.0.run(
                "UPDATE snippet SET title = ?1, body = ?2 WHERE id = ?3",
                &[
                    Value::Text(&title),
                    Value::Text(&body),
                    Value::Integer(entity.local_id),
                ],
            )?;
            entity.local_id
        };
        if has_edits {
            self.0.run(
                "INSERT INTO snippet_image (snippet_id, uti, original_blob, thumbnail_blob)
                 SELECT ?2, uti, original_blob, thumbnail_blob FROM incoming.snippet_image
                 WHERE snippet_id = ?1 AND NOT EXISTS (SELECT 1 FROM snippet_image WHERE snippet_id = ?2)",
                &[Value::Integer(entity.remote_id), Value::Integer(id)],
            )?;
        }
        Ok(id)
    }

    fn merge_clip(&self, entity: &Entity, has_edits: bool) -> Result<i64> {
        let remote = [Value::Integer(entity.remote_id)];
        self.0.run(
            "INSERT OR IGNORE INTO clip_payload (kind, fingerprint, uti, size_bytes, preview, search_text, text_body, width, height)
             SELECT p.kind, p.fingerprint, p.uti, p.size_bytes, p.preview, p.search_text, p.text_body, p.width, p.height
             FROM incoming.clip_event e JOIN incoming.clip_payload p ON p.id = e.payload_id WHERE e.id = ?1",
            &remote,
        )?;
        self.0.run(
            "INSERT OR IGNORE INTO clip_image (payload_id, original_blob, thumbnail_blob)
             SELECT p.id, i.original_blob, i.thumbnail_blob FROM incoming.clip_event e
             JOIN incoming.clip_payload r ON r.id = e.payload_id
             JOIN incoming.clip_image i ON i.payload_id = r.id
             JOIN clip_payload p ON p.fingerprint = r.fingerprint WHERE e.id = ?1",
            &remote,
        )?;
        let title_columns = if has_edits {
            "e.title, e.search_title"
        } else {
            "NULL, NULL"
        };
        let mut row = self.0.prepare(
            &format!(
                "SELECT p.id, e.saved_at, e.source, {title_columns} FROM incoming.clip_event e
                     JOIN incoming.clip_payload r ON r.id = e.payload_id
                     JOIN clip_payload p ON p.fingerprint = r.fingerprint WHERE e.id = ?1"
            ),
            &remote,
        )?;
        if !row.step()? {
            return Err(invalid_archive());
        }
        let payload = row.integer(0);
        let saved_at = row.integer(1);
        let source = row.text(2).ok_or_else(invalid_archive)?;
        let title = row.text(3);
        let search_title = row.text(4);
        drop(row);
        let title = title.as_deref().map_or(Value::Null, Value::Text);
        let search_title = search_title.as_deref().map_or(Value::Null, Value::Text);
        if entity.local_id == 0 {
            self.0.run(
                "INSERT INTO clip_event (payload_id, saved_at, source, batch_id, ordinal, title, search_title)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
                &[Value::Integer(payload), Value::Integer(saved_at), Value::Text(&source),
                  Value::Text(&format!("cloud:{}", entity.key)), title, search_title],
            )?;
            Ok(self.0.last_id())
        } else {
            let local_id = Value::Integer(entity.local_id);
            let old_payload = {
                let mut local = self.0.prepare(
                    "SELECT payload_id FROM clip_event WHERE id = ?1",
                    std::slice::from_ref(&local_id),
                )?;
                local.step()?;
                local.integer(0)
            };
            self.0.run(
                "UPDATE clip_event SET payload_id = ?1,
                    title = CASE WHEN ?4 THEN ?2 ELSE title END,
                    search_title = CASE WHEN ?4 THEN ?3 ELSE search_title END
                 WHERE id = ?5",
                &[
                    Value::Integer(payload),
                    title,
                    search_title,
                    Value::Integer(has_edits.into()),
                    local_id,
                ],
            )?;
            if old_payload != payload {
                self.remove_unused_payload(old_payload)?;
            }
            Ok(entity.local_id)
        }
    }
}

#[derive(serde::Serialize)]
pub(crate) struct StateChange {
    version: i64,
}

fn invalid_archive() -> Error {
    Error::new("cloudArchive", "invalid or incompatible iCloud replica")
}
