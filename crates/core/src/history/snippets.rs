use super::{History, Value};
use crate::{Error, Result};
use serde_json::{Value as Json, json};
use std::path::Path;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS snippet (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    body TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS snippet_collection (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE
);
CREATE TABLE IF NOT EXISTS snippet_membership (
    snippet_id INTEGER PRIMARY KEY REFERENCES snippet(id) ON DELETE CASCADE,
    collection_id INTEGER NOT NULL REFERENCES snippet_collection(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS snippet_membership_collection ON snippet_membership(collection_id);";

pub(super) const ATTACHMENTS_SCHEMA: &str = "
CREATE TABLE snippet_image (
    snippet_id INTEGER PRIMARY KEY REFERENCES snippet(id) ON DELETE CASCADE,
    uti TEXT NOT NULL,
    original_blob BLOB NOT NULL,
    thumbnail_blob BLOB
);";

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum ClearGroup {
    All,
    Ungrouped,
    Collection { id: i64 },
}

impl History {
    pub(crate) fn snippets(
        &self,
        before: Option<i64>,
        limit: usize,
        collection: Option<i64>,
        query: &str,
    ) -> Result<Json> {
        let limit = limit.clamp(1, 100);
        self.transaction("BEGIN", || {
            let mut rows = self.0.prepare(
                "SELECT s.id, s.title, substr(s.body, 1, 180),
                        CASE WHEN i.snippet_id IS NULL THEN 'text' ELSE 'image' END
                 FROM snippet s
                 LEFT JOIN snippet_membership m ON m.snippet_id = s.id
                 LEFT JOIN snippet_image i ON i.snippet_id = s.id
                 WHERE (?1 IS NULL OR s.id < ?1) AND (?3 IS NULL OR m.collection_id = ?3)
                   AND (?4 = '' OR instr(lower(s.title), lower(?4)) > 0 OR instr(lower(s.body), lower(?4)) > 0)
                 ORDER BY s.id DESC LIMIT ?2",
                &[
                    before.map_or(Value::Null, Value::Integer),
                    Value::Integer(limit as i64 + 1),
                    collection.map_or(Value::Null, Value::Integer),
                    Value::Text(query.trim()),
                ],
            )?;
            let mut items = Vec::new();
            while rows.step()? {
                items.push(
                    json!({"id": rows.integer(0), "title": rows.text(1), "preview": rows.text(2), "kind": rows.text(3)}),
                );
            }
            let next = if items.len() > limit {
                items.pop();
                items.last().and_then(|item| item["id"].as_i64())
            } else {
                None
            };
            Ok(json!({"items": items, "nextCursor": next, "version": self.state()?.version}))
        })
    }

    pub(crate) fn snippet(&self, id: i64) -> Result<Json> {
        let mut row = self.0.prepare(
            "SELECT s.title, s.body, m.collection_id,
                    CASE WHEN i.snippet_id IS NULL THEN 'text' ELSE 'image' END
             FROM snippet s
             LEFT JOIN snippet_membership m ON m.snippet_id = s.id
             LEFT JOIN snippet_image i ON i.snippet_id = s.id WHERE s.id = ?1",
            &[Value::Integer(id)],
        )?;
        if !row.step()? {
            return Err(Error::new("notFound", "snippet does not exist"));
        }
        let collection_id = match row.integer(2) {
            0 => None,
            id => Some(id),
        };
        Ok(
            json!({"id": id, "title": row.text(0), "text": row.text(1), "collectionId": collection_id, "kind": row.text(3)}),
        )
    }

    pub(crate) fn save_snippet(
        &self,
        id: Option<i64>,
        title: &str,
        text: &str,
        collection: Option<i64>,
    ) -> Result<Json> {
        self.transaction("BEGIN IMMEDIATE", || {
            let title = title.trim();
            let image = match id {
                Some(id) => self.snippet(id)?["kind"] == "image",
                None => false,
            };
            if !image && text.trim().is_empty() {
                return Err(Error::new("emptySnippet", "snippet text is required"));
            }
            let text = if image { "" } else { text };
            let id = if let Some(id) = id {
                self.0.run(
                    "UPDATE snippet SET title = ?1, body = ?2 WHERE id = ?3",
                    &[Value::Text(title), Value::Text(text), Value::Integer(id)],
                )?;
                id
            } else {
                self.0.run(
                    "INSERT INTO snippet (title, body) VALUES (?1, ?2)",
                    &[Value::Text(title), Value::Text(text)],
                )?;
                self.0.last_id()
            };
            self.set_snippet_collection(id, collection)?;
            self.bump_version()?;
            Ok(json!({"id": id, "version": self.state()?.version}))
        })
    }

    fn set_snippet_collection(&self, id: i64, collection: Option<i64>) -> Result<()> {
        match collection {
            Some(collection) => self.0.run(
                "INSERT INTO snippet_membership (snippet_id, collection_id) VALUES (?1, ?2)
                 ON CONFLICT(snippet_id) DO UPDATE SET collection_id = excluded.collection_id",
                &[Value::Integer(id), Value::Integer(collection)],
            )?,
            None => self.0.run(
                "DELETE FROM snippet_membership WHERE snippet_id = ?1",
                &[Value::Integer(id)],
            )?,
        }
        Ok(())
    }

    pub(crate) fn add_clip_to_collection(&self, id: i64, collection: i64) -> Result<Json> {
        self.transaction("BEGIN IMMEDIATE", || {
            let clip = [Value::Integer(id)];
            if !self
                .0
                .prepare("SELECT 1 FROM clip_event WHERE id = ?1", &clip)?
                .step()?
            {
                return Err(Error::new("notFound", "history entry no longer exists"));
            }
            let group = [Value::Integer(collection)];
            if !self
                .0
                .prepare("SELECT 1 FROM snippet_collection WHERE id = ?1", &group)?
                .step()?
            {
                return Err(Error::new("notFound", "collection no longer exists"));
            }
            self.0.run(
                "INSERT INTO snippet (title, body)
                 SELECT coalesce(e.title, ''), coalesce(p.text_body, '') FROM clip_event e
                 JOIN clip_payload p ON p.id = e.payload_id WHERE e.id = ?1",
                &clip,
            )?;
            let snippet = self.0.last_id();
            self.0.run(
                "INSERT INTO snippet_image (snippet_id, uti, original_blob, thumbnail_blob)
                 SELECT ?2, p.uti, i.original_blob, i.thumbnail_blob FROM clip_event e
                 JOIN clip_payload p ON p.id = e.payload_id
                 JOIN clip_image i ON i.payload_id = p.id WHERE e.id = ?1",
                &[Value::Integer(id), Value::Integer(snippet)],
            )?;
            self.set_snippet_collection(snippet, Some(collection))?;
            self.bump_version()?;
            Ok(json!({"id": snippet, "version": self.state()?.version}))
        })
    }

    pub(crate) fn output_snippet_image(
        &self,
        id: i64,
        path: &Path,
        thumbnail: bool,
        max_bytes: Option<usize>,
    ) -> Result<Json> {
        let mut row = self.0.prepare(
            "SELECT uti, thumbnail_blob IS NOT NULL FROM snippet_image WHERE snippet_id = ?1",
            &[Value::Integer(id)],
        )?;
        if !row.step()? || (thumbnail && row.integer(1) == 0) {
            return Err(Error::new("notFound", "requested image is unavailable"));
        }
        let uti = row.text(0).expect("image UTI");
        self.write_image(c"snippet_image", id, path, thumbnail, &uti, max_bytes)
    }

    pub(crate) fn collection_storage(&self) -> Result<Json> {
        let mut rows = self.0.prepare(
            "WITH usage AS (
                 SELECT m.collection_id, count(*) AS count,
                        sum(length(CAST(s.title AS BLOB)) + length(CAST(s.body AS BLOB))
                         + coalesce(length(i.original_blob), 0) + coalesce(length(i.thumbnail_blob), 0)) AS bytes
                 FROM snippet s
                 LEFT JOIN snippet_membership m ON m.snippet_id = s.id
                 LEFT JOIN snippet_image i ON i.snippet_id = s.id
                 GROUP BY m.collection_id
             )
             SELECT c.id, c.name, coalesce(u.count, 0), coalesce(u.bytes, 0)
             FROM snippet_collection c LEFT JOIN usage u ON u.collection_id = c.id
             UNION ALL
             SELECT NULL, '未分类', count, bytes FROM usage WHERE collection_id IS NULL
             ORDER BY 1",
            &[],
        )?;
        let mut count = 0;
        let mut bytes = 0;
        let mut collections = Vec::new();
        while rows.step()? {
            let id = Some(rows.integer(0)).filter(|id| *id != 0);
            let collection_count = rows.integer(2);
            let collection_bytes = rows.integer(3);
            collections.push(json!({"id": id, "name": rows.text(1), "count": collection_count, "bytes": collection_bytes}));
            count += collection_count;
            bytes += collection_bytes;
        }
        Ok(json!({"count": count, "bytes": bytes, "collections": collections}))
    }

    pub(crate) fn delete_snippet(&self, id: i64) -> Result<Json> {
        self.transaction("BEGIN IMMEDIATE", || {
            self.snippet(id)?;
            self.0
                .run("DELETE FROM snippet WHERE id = ?1", &[Value::Integer(id)])?;
            self.bump_version()?;
            Ok(json!({"version": self.state()?.version}))
        })
    }

    pub(crate) fn clear_snippets(&self, group: ClearGroup) -> Result<Json> {
        self.transaction("BEGIN IMMEDIATE", || {
            match group {
                ClearGroup::All => self.0.run("DELETE FROM snippet", &[])?,
                ClearGroup::Ungrouped => self.0.run(
                    "DELETE FROM snippet WHERE id NOT IN (SELECT snippet_id FROM snippet_membership)",
                    &[],
                )?,
                ClearGroup::Collection { id } => self.0.run(
                    "DELETE FROM snippet WHERE id IN (
                         SELECT snippet_id FROM snippet_membership WHERE collection_id = ?1
                     )",
                    &[Value::Integer(id)],
                )?,
            }
            self.bump_version()?;
            Ok(json!({"version": self.state()?.version}))
        })
    }
    pub(crate) fn collections(&self) -> Result<Json> {
        let mut rows = self.0.prepare(
            "SELECT id, name, icon FROM snippet_collection ORDER BY id",
            &[],
        )?;
        let mut items = Vec::new();
        while rows.step()? {
            items.push(json!({"id": rows.integer(0), "name": rows.text(1), "icon": rows.text(2)}));
        }
        Ok(json!({"items": items}))
    }

    pub(crate) fn save_collection(
        &self,
        id: Option<i64>,
        name: &str,
        icon: Option<&str>,
    ) -> Result<Json> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::new("emptyCollection", "collection name is required"));
        }
        self.transaction("BEGIN IMMEDIATE", || {
            let mut existing = self.0.prepare(
                "SELECT id FROM snippet_collection WHERE name = ?1 AND (?2 IS NULL OR id <> ?2)",
                &[Value::Text(name), id.map_or(Value::Null, Value::Integer)],
            )?;
            if existing.step()? {
                return Err(Error::new(
                    "duplicateCollection",
                    "collection name already exists",
                ));
            }
            drop(existing);
            let id = if let Some(id) = id {
                self.0.run(
                    "UPDATE snippet_collection SET name = ?1, icon = coalesce(?2, icon) WHERE id = ?3",
                    &[Value::Text(name), icon.map_or(Value::Null, Value::Text), Value::Integer(id)],
                )?;
                id
            } else {
                self.0.run(
                    "INSERT INTO snippet_collection (name, icon) VALUES (?1, ?2)",
                    &[Value::Text(name), Value::Text(icon.unwrap_or("folder"))],
                )?;
                self.0.last_id()
            };
            self.bump_version()?;
            Ok(json!({"id": id, "version": self.state()?.version}))
        })
    }

    pub(crate) fn delete_collection(&self, id: i64) -> Result<Json> {
        self.transaction("BEGIN IMMEDIATE", || {
            self.0.run(
                "DELETE FROM snippet_collection WHERE id = ?1",
                &[Value::Integer(id)],
            )?;
            self.bump_version()?;
            Ok(json!({"version": self.state()?.version}))
        })
    }
}
