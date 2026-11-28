use super::*;
use crate::import::TRANSFER_BUFFER;
use crate::sqlite::Database;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use tempfile::TempDir;

struct Fixture {
    dir: TempDir,
    database: CString,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        let database = CString::new(path.as_os_str().as_bytes()).unwrap();
        let fixture = Self { dir, database };
        fixture.request(json!({ "op": "state" }));
        fixture
    }

    fn request(&self, request: Json) -> Json {
        self.try_request(request).unwrap()
    }

    fn try_request(&self, request: Json) -> Result<Json> {
        execute(
            &self.database,
            false,
            serde_json::from_value(request).unwrap(),
        )
    }

    fn save(&self, batch: &str, automatic: bool, items: Vec<Json>) -> Json {
        let epoch = self.request(json!({ "op": "state" }))["epoch"].clone();
        self.request(json!({
            "op": "save",
            "batchId": batch,
            "epoch": epoch,
            "source": if automatic { "keyboard" } else { "share" },
            "automatic": automatic,
            "items": items
        }))
    }

    fn entries(&self) -> Vec<Json> {
        self.request(json!({ "op": "list" }))["items"]
            .as_array()
            .unwrap()
            .to_vec()
    }

    fn import_latest(&self, batch: &str, items: Vec<Json>) -> Json {
        let epoch = self.request(json!({ "op": "state" }))["epoch"].clone();
        self.request(json!({
            "op": "save",
            "batchId": batch,
            "epoch": epoch,
            "source": "app",
            "automatic": false,
            "deduplicateLatest": true,
            "items": items
        }))
    }
}

fn text(ordinal: i64, value: &str) -> Json {
    json!({ "ordinal": ordinal, "kind": "text", "text": value })
}

fn remove_schema_v7(database: &Database) {
    database
        .exec(
            "DROP TRIGGER cloud_clip_update;
         DROP TABLE snippet_image;
         ALTER TABLE clip_event DROP COLUMN search_title;
         ALTER TABLE clip_event DROP COLUMN title;
         PRAGMA user_version = 6;",
        )
        .unwrap();
}

#[test]
fn text_round_trips_and_search_matches_unicode_and_literal_characters() {
    let fixture = Fixture::new();
    let text_value = "  混合 🐈\nÆther %_\0\n";
    fixture.save("first", false, vec![text(0, text_value)]);

    let list = fixture.request(json!({ "op": "list", "query": "æther %_" }));
    let entry = &list["items"][0];
    assert_eq!(entry["preview"], text_value);
    assert_eq!(entry["sizeBytes"], text_value.len());
    assert!(entry.get("text").is_none());
    let detail = fixture.request(json!({ "op": "detail", "id": entry["id"] }));
    assert_eq!(detail["text"], text_value);
    assert_eq!(
        fixture.request(json!({ "op": "list", "query": "%" }))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        fixture.request(json!({ "op": "list", "query": "absent" }))["items"],
        json!([])
    );
}

#[test]
fn list_pages_by_id_with_a_stable_cursor() {
    let fixture = Fixture::new();
    for batch in ["A", "B", "C"] {
        fixture.save(batch, false, vec![text(0, batch)]);
    }
    let page = fixture.request(json!({ "op": "list", "kind": "text", "limit": 2 }));
    assert_eq!(page["items"][0]["preview"], "C");
    assert_eq!(page["items"][1]["preview"], "B");

    fixture.save("D", false, vec![text(0, "D")]);
    let next = fixture.request(json!({ "op": "list", "limit": 2, "before": page["nextCursor"] }));
    assert_eq!(next["items"][0]["preview"], "A");
    assert_eq!(next["items"].as_array().unwrap().len(), 1);
    assert!(next["nextCursor"].is_null());
}

#[test]
fn auto_observations_merge_until_different_content_is_seen() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.save("A keyboard", true, vec![text(0, "A")])["saved"],
        1
    );
    let same = fixture.request(json!({
        "op": "save", "source": "app", "epoch": 0, "automatic": true,
        "batchId": "A app", "items": [text(0, "A")]
    }));
    assert_eq!(same["saved"], 0);
    fixture.save("B keyboard", true, vec![text(0, "B")]);
    fixture.save("A copied again", true, vec![text(0, "A")]);
    fixture.save("A shared", false, vec![text(0, "A")]);
    assert_eq!(fixture.entries().len(), 4);
}

#[test]
fn explicit_partial_retry_saves_each_ordinal_once() {
    let fixture = Fixture::new();
    fixture.save("batch", false, vec![text(2, "C"), text(0, "A")]);
    let retried = fixture.save(
        "batch",
        false,
        vec![text(1, "B"), text(0, "A"), text(2, "C")],
    );
    assert_eq!(retried["saved"], 1);
    let entries = fixture.entries();
    assert_eq!(
        entries
            .iter()
            .map(|item| item["preview"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );
}

#[test]
fn manual_import_skips_only_the_latest_matching_content() {
    let fixture = Fixture::new();
    let a = text(0, "A 🌱");
    let first = fixture.import_latest("first import", vec![a.clone()]);
    assert_eq!(first["saved"], 1);

    let duplicate = fixture.import_latest("second tap", vec![a.clone()]);
    assert_eq!(duplicate["saved"], 0);
    assert_eq!(duplicate["version"], first["version"]);

    fixture.save("B shared", false, vec![text(0, "B")]);
    assert_eq!(
        fixture.import_latest("A again", vec![a.clone()])["saved"],
        1
    );
    assert_eq!(fixture.save("A shared", false, vec![a.clone()])["saved"], 1);
    let copy = fixture.request(json!({
        "op": "save", "batchId": "A manually copied", "epoch": 0, "source": "app",
        "automatic": false, "items": [a]
    }));
    assert_eq!(copy["saved"], 1);
}

#[test]
fn manual_import_compares_images_and_keeps_new_items_in_a_retried_batch() {
    let fixture = Fixture::new();
    let path = fixture.dir.path().join("imported-image");
    fs::write(&path, b"original image bytes").unwrap();
    let image = json!({
        "ordinal": 1, "kind": "image", "path": path, "uti": "public.png",
        "width": 40, "height": 20
    });
    let clipboard = vec![text(0, "caption"), image.clone()];
    assert_eq!(
        fixture.import_latest("image", clipboard.clone())["saved"],
        2
    );
    assert_eq!(
        fixture.import_latest("second tap", clipboard.clone())["saved"],
        0
    );
    fs::write(&path, b"different image bytes").unwrap();
    assert_eq!(fixture.import_latest("new image", clipboard)["saved"], 2);

    assert_eq!(
        fixture.import_latest("retry", vec![text(0, "same text twice")])["saved"],
        1
    );
    assert_eq!(
        fixture.import_latest("retry", vec![text(1, "same text twice")])["saved"],
        1
    );
    assert_eq!(
        fixture.import_latest("retry", vec![text(1, "same text twice")])["saved"],
        0
    );
}

#[test]
fn clear_rejects_batches_started_before_it_and_keeps_settings() {
    let fixture = Fixture::new();
    let settings = fixture.request(json!({ "op": "settings", "keyboardCapture": true }));
    assert_eq!(settings["keyboardCapture"], true);
    assert_eq!(settings["appCapture"], false);
    fixture.save("first", true, vec![text(0, "A")]);
    let cleared = fixture.request(json!({ "op": "clear" }));
    let error = fixture
        .try_request(json!({
            "op": "save", "batchId": "old", "epoch": settings["epoch"], "source": "keyboard",
            "automatic": true, "items": [text(0, "A")]
        }))
        .unwrap_err();
    assert_eq!(error.code, "cleared");
    assert!(fixture.entries().is_empty());
    assert_eq!(cleared["keyboardCapture"], true);
    fixture.save("new", true, vec![text(0, "A")]);
    assert_eq!(fixture.entries().len(), 1);
}

#[test]
fn image_data_and_thumbnail_round_trip_across_multiple_buffers() {
    let fixture = Fixture::new();
    let image_path = fixture.dir.path().join("image");
    let thumbnail_path = fixture.dir.path().join("thumb");
    let image: Vec<_> = (0..(TRANSFER_BUFFER * 3 + 21))
        .map(|n| (n % 251) as u8)
        .collect();
    let thumbnail = b"thumbnail";
    fs::write(&image_path, &image).unwrap();
    fs::write(&thumbnail_path, thumbnail).unwrap();
    let item = json!({
        "ordinal": 0, "kind": "image", "path": image_path,
        "thumbnailPath": thumbnail_path, "uti": "public.png",
        "width": 400, "height": 200
    });
    fixture.save("batch", false, vec![item.clone()]);
    fixture.save("later", false, vec![item]);

    let entries = fixture.entries();
    let id = &entries[0]["id"];
    fixture.request(json!({ "op": "delete", "id": entries[1]["id"] }));
    assert_eq!(fixture.entries().len(), 1);
    assert_eq!(entries[0]["width"], 400);
    let output = fixture.dir.path().join("export");
    let limited = fixture
        .try_request(json!({ "op": "exportImage", "id": id, "path": output, "maxBytes": 10 }))
        .unwrap_err();
    assert_eq!(limited.code, "tooLarge");
    assert!(!output.exists());
    let exported = fixture.request(json!({ "op": "exportImage", "id": id, "path": output }));
    assert_eq!(exported["uti"], "public.png");
    assert_eq!(fs::read(&output).unwrap(), image);
    fixture.request(json!({ "op": "thumbnail", "id": id, "path": output }));
    assert_eq!(fs::read(&output).unwrap(), thumbnail);
    fixture.request(json!({ "op": "delete", "id": id }));
    assert_eq!(
        fixture
            .try_request(json!({ "op": "detail", "id": id }))
            .unwrap_err()
            .code,
        "notFound"
    );
    let db = Database::open(&fixture.database, true).unwrap();
    let mut rows = db
        .prepare(
            "SELECT (SELECT count(*) FROM clip_payload), (SELECT count(*) FROM clip_image)",
            &[],
        )
        .unwrap();
    assert!(rows.step().unwrap());
    assert_eq!((rows.integer(0), rows.integer(1)), (0, 0));
}

#[test]
fn read_only_connection_opens_history_and_rejects_writes() {
    let fixture = Fixture::new();
    fixture.save("initial", false, vec![text(0, "persisted")]);

    let list = execute(
        &fixture.database,
        true,
        Request::List {
            kind: None,
            query: None,
            before: None,
            limit: None,
        },
    )
    .unwrap();
    assert_eq!(list["items"][0]["preview"], "persisted");
    assert_eq!(
        execute(&fixture.database, true, Request::Clear)
            .unwrap_err()
            .code,
        "readOnly"
    );
}

#[test]
fn simultaneous_writers_preserve_both_items() {
    let fixture = Fixture::new();
    let ready = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        for name in ["A", "B"] {
            let fixture = &fixture;
            let ready = &ready;
            scope.spawn(move || {
                ready.wait();
                fixture.save(name, false, vec![text(0, name)]);
            });
        }
        ready.wait();
    });
    let mut previews: Vec<_> = fixture
        .entries()
        .into_iter()
        .map(|item| item["preview"].as_str().unwrap().to_owned())
        .collect();
    previews.sort();
    assert_eq!(previews, ["A", "B"]);
}

#[test]
fn c_api_returns_success_and_error_envelopes() {
    let fixture = Fixture::new();
    let request = c"{\"op\":\"state\"}";
    let result = unsafe { clip_core_call(fixture.database.as_ptr(), false, request.as_ptr()) };
    let response: Json =
        unsafe { serde_json::from_slice(CStr::from_ptr(result).to_bytes()).unwrap() };
    unsafe { clip_core_free(result) };
    assert_eq!(response["ok"]["epoch"], 0);
    let bad = c"{\"op\":\"unknown\"}";
    let result = unsafe { clip_core_call(fixture.database.as_ptr(), false, bad.as_ptr()) };
    let response: Json =
        unsafe { serde_json::from_slice(CStr::from_ptr(result).to_bytes()).unwrap() };
    unsafe { clip_core_free(result) };
    assert_eq!(response["error"]["code"], "invalidRequest");
}

#[test]
fn snippets_migrate_and_survive_clearing_history() {
    let fixture = Fixture::new();
    fixture.save("previous", false, vec![text(0, "history")]);
    {
        let database = Database::open(&fixture.database, false).unwrap();
        remove_schema_v7(&database);
        database
            .exec("DROP TABLE snippet; ALTER TABLE snippet_collection DROP COLUMN icon; PRAGMA user_version = 1;")
            .unwrap();
    }
    let body = "   预约模板 📅\n第二行  ";
    let saved = fixture.request(json!({"op": "saveSnippet", "title": " 预约 ", "text": body}));
    let id = saved["id"].clone();
    assert_eq!(fixture.entries().len(), 1);
    assert_eq!(
        fixture.request(json!({"op": "snippets"}))["items"][0]["title"],
        "预约"
    );
    assert_eq!(
        fixture.request(json!({"op": "snippet", "id": id}))["text"],
        body
    );

    fixture.request(json!({"op": "clear"}));
    assert!(fixture.entries().is_empty());
    assert_eq!(
        fixture.request(json!({"op": "snippet", "id": id}))["text"],
        body
    );
    fixture.request(json!({"op": "saveSnippet", "id": id, "title": "", "text": "已编辑"}));
    assert_eq!(
        fixture.request(json!({"op": "snippet", "id": id}))["text"],
        "已编辑"
    );
    fixture.request(json!({"op": "deleteSnippet", "id": id}));
    assert_eq!(
        fixture.request(json!({"op": "snippets"}))["items"],
        json!([])
    );
}

#[test]
fn collections_filter_and_delete_without_losing_snippets() {
    let fixture = Fixture::new();
    let ungrouped = fixture.request(json!({"op": "saveSnippet", "title": "", "text": "未分组"}));
    {
        let database = Database::open(&fixture.database, false).unwrap();
        remove_schema_v7(&database);
        database.exec("DROP TABLE snippet_membership; DROP TABLE snippet_collection; PRAGMA user_version = 2;").unwrap();
    }
    let work = fixture.request(json!({"op": "saveCollection", "name": " 工作 "}))["id"].clone();
    let travel = fixture.request(json!({"op": "saveCollection", "name": "旅行"}))["id"].clone();
    let id = fixture.request(
        json!({"op": "saveSnippet", "title": "模板", "text": "正文", "collectionId": work}),
    )["id"]
        .clone();
    let page = fixture.request(json!({"op": "snippets", "collectionId": work}));
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["id"], id);
    assert_eq!(
        fixture.request(json!({"op": "snippet", "id": ungrouped["id"]}))["collectionId"],
        Json::Null
    );
    fixture.request(json!({"op": "saveSnippet", "id": id, "title": "模板", "text": "正文", "collectionId": travel}));
    assert_eq!(
        fixture.request(json!({"op": "snippets", "collectionId": work}))["items"],
        json!([])
    );
    fixture.request(json!({"op": "saveCollection", "id": travel, "name": "出游"}));
    assert_eq!(
        fixture.request(json!({"op": "collections"}))["items"][1]["name"],
        "出游"
    );
    fixture.request(json!({"op": "deleteCollection", "id": travel}));
    let remaining = fixture.request(json!({"op": "snippet", "id": id}));
    assert_eq!(remaining["text"], "正文");
    assert_eq!(remaining["collectionId"], Json::Null);
    assert_eq!(
        fixture.request(json!({"op": "snippets"}))["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn history_policy_defaults_to_500_records_and_applies_both_limits() {
    let fixture = Fixture::new();
    assert_eq!(
        fixture.request(json!({"op": "historyManagement"}))["retention"],
        json!({"maxRecords": 500, "maxDays": null})
    );
    fixture.save("old", false, vec![text(0, "old")]);
    {
        let db = Database::open(&fixture.database, false).unwrap();
        remove_schema_v7(&db);
        db.exec(
            "UPDATE clip_event SET saved_at = unixepoch() - 2 * 86400;
                 DROP TABLE history_retention; ALTER TABLE snippet_collection DROP COLUMN icon;
                 PRAGMA user_version = 3;",
        )
        .unwrap();
    }
    let management = fixture.request(json!({"op": "historyManagement"}));
    assert_eq!(
        management["retention"],
        json!({"maxRecords": 500, "maxDays": null})
    );
    assert_eq!(fixture.entries().len(), 1);
    fixture.save("new", false, vec![text(0, "new-1"), text(1, "new-2")]);
    fixture.request(json!({"op": "setRetention", "maxDays": 1, "maxRecords": 2}));
    assert_eq!(
        fixture
            .entries()
            .iter()
            .map(|e| e["preview"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["new-2", "new-1"]
    );
    fixture.save("latest", true, vec![text(0, "latest")]);
    assert_eq!(
        fixture
            .entries()
            .iter()
            .map(|e| e["preview"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["latest", "new-2"]
    );
    {
        let db = Database::open(&fixture.database, false).unwrap();
        db.exec("UPDATE clip_event SET saved_at = unixepoch() - 2 * 86400 WHERE batch_id = 'new';")
            .unwrap();
    }
    fixture.request(json!({"op": "maintainHistory"}));
    assert_eq!(fixture.entries().len(), 1);
    fixture.request(json!({"op": "setRetention"}));
    assert_eq!(
        fixture.request(json!({"op": "historyManagement"}))["retention"],
        json!({"maxRecords": null, "maxDays": null})
    );
}

#[test]
fn history_stats_deduplicate_payloads_and_clean_only_the_confirmed_scope() {
    let fixture = Fixture::new();
    fixture.save("year", false, vec![text(0, "shared")]);
    fixture.save("month", false, vec![text(0, "month")]);
    fixture.save("week", false, vec![text(0, "week")]);
    fixture.save("day", false, vec![text(0, "day")]);
    fixture.save("recent", false, vec![text(0, "shared")]);
    fixture.request(json!({"op":"saveSnippet", "title":"kept", "text":"custom"}));
    {
        let db = Database::open(&fixture.database, false).unwrap();
        db.exec("UPDATE clip_event SET saved_at = unixepoch() - 86400 * CASE batch_id
                 WHEN 'year' THEN 400 WHEN 'month' THEN 45 WHEN 'week' THEN 8 WHEN 'day' THEN 2 ELSE 0 END;").unwrap();
    }
    let stats = fixture.request(json!({"op":"historyManagement"}))["stats"].clone();
    assert_eq!(
        stats,
        json!([
            {"scope":"all","count":5,"bytes":18},
            {"scope":"day","count":4,"bytes":18},
            {"scope":"week","count":3,"bytes":15},
            {"scope":"month","count":2,"bytes":11},
            {"scope":"year","count":1,"bytes":6}
        ])
    );
    fixture.request(json!({"op":"cleanHistory","scope":"week"}));
    assert_eq!(
        fixture
            .entries()
            .iter()
            .map(|e| e["preview"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["shared", "day"]
    );
    assert_eq!(
        fixture.request(json!({"op":"snippets"}))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn collection_icons_migrate_default_and_preserve_emoji() {
    let fixture = Fixture::new();
    fixture.request(json!({"op":"saveCollection","name":"旧集合"}));
    {
        let db = Database::open(&fixture.database, false).unwrap();
        remove_schema_v7(&db);
        db.exec("ALTER TABLE snippet_collection DROP COLUMN icon; PRAGMA user_version = 4;")
            .unwrap();
    }
    assert_eq!(
        fixture.request(json!({"op":"collections"}))["items"][0]["icon"],
        "folder"
    );
    let id =
        fixture.request(json!({"op":"saveCollection","name":"出门","icon":"👩🏽‍💻"}))["id"].clone();
    fixture.request(json!({"op":"saveCollection","id":id,"name":"旅行"}));
    assert_eq!(
        fixture.request(json!({"op":"collections"}))["items"][1]["icon"],
        "👩🏽‍💻"
    );
    fixture.request(json!({"op":"saveCollection","id":id,"name":"旅行","icon":"airplane"}));
    assert_eq!(
        fixture.request(json!({"op":"collections"}))["items"][1]["icon"],
        "airplane"
    );
}

#[test]
fn cloud_replicas_merge_text_images_membership_and_deletions() {
    let first = Fixture::new();
    let second = Fixture::new();
    first.save("first-only", false, vec![text(0, "A")]);
    second.save("second-only", false, vec![text(0, "B")]);
    let image = first.dir.path().join("photo.png");
    fs::write(&image, b"image-attachment").unwrap();
    first.save(
        "photo",
        false,
        vec![json!({
            "ordinal": 0, "kind": "image", "path": image,
            "uti": "public.png", "width": 10, "height": 10,
        })],
    );
    let group =
        first.request(json!({"op": "saveCollection", "name": "出游", "icon": "🌅"}))["id"].clone();
    first.request(
        json!({"op": "saveSnippet", "title": "行程", "text": "正文", "collectionId": group}),
    );

    let older = first.dir.path().join("older.sqlite");
    first.request(json!({"op": "cloudExport", "path": older}));
    let before = second.request(json!({"op": "cloudState"}))["generation"].clone();
    let merge = second.request(json!({"op": "cloudMerge", "path": older}));
    assert_eq!(
        second.request(json!({"op": "cloudMerge", "path": older})),
        merge
    );
    assert_eq!(
        second.request(json!({"op": "cloudState"}))["generation"],
        before
    );
    assert_eq!(second.entries().len(), 3);
    let collection = second.request(json!({"op": "collections"}))["items"][0].clone();
    assert_eq!(collection["icon"], "🌅");
    let snippets = second.request(json!({"op": "snippets", "collectionId": collection["id"]}));
    let shortcut = snippets["items"][0]["id"].clone();
    assert_eq!(snippets["items"][0]["preview"], "正文");
    let photo = second
        .entries()
        .into_iter()
        .find(|entry| entry["kind"] == "image")
        .unwrap();
    let exported = second.dir.path().join("photo-export.png");
    second.request(json!({"op": "exportImage", "id": photo["id"], "path": exported}));
    assert_eq!(fs::read(exported).unwrap(), b"image-attachment");

    second.request(json!({"op": "delete", "id": photo["id"]}));
    second.request(json!({"op": "saveSnippet", "id": shortcut, "title": "行程", "text": "修改", "collectionId": collection["id"]}));
    let newer = second.dir.path().join("newer.sqlite");
    second.request(json!({"op": "cloudExport", "path": newer}));
    first.request(json!({"op": "cloudMerge", "path": newer}));
    assert_eq!(first.entries().len(), 2);
    assert!(first.entries().iter().all(|entry| entry["kind"] == "text"));
    let changed = first.request(json!({"op": "snippets", "collectionId": group}));
    assert_eq!(changed["items"][0]["preview"], "修改");
    first.request(json!({"op": "cloudMerge", "path": older}));
    assert_eq!(first.entries().len(), 2);
    assert_eq!(
        first.request(json!({"op": "snippets", "collectionId": group})),
        changed
    );
}

#[test]
fn editing_a_history_entry_preserves_other_events_with_the_same_text() {
    let fixture = Fixture::new();
    fixture.save("first", false, vec![text(0, "原文")]);
    fixture.save("second", false, vec![text(0, "原文")]);
    let entries = fixture.entries();
    let first = &entries[0]["id"];
    let second = &entries[1]["id"];
    let version = fixture.request(json!({"op": "state"}))["version"]
        .as_i64()
        .unwrap();

    let changed = fixture
        .request(json!({"op": "editClip", "id": first, "title": "  Æther  ", "text": "新内容"}));
    assert_eq!(changed["version"], version + 1);
    let edited = fixture.request(json!({"op": "detail", "id": first}));
    assert_eq!(edited["title"], "Æther");
    assert_eq!(edited["text"], "新内容");
    assert_eq!(edited["savedAt"], entries[0]["savedAt"]);
    assert_eq!(
        fixture.request(json!({"op": "detail", "id": second}))["text"],
        "原文"
    );
    assert_eq!(
        fixture.request(json!({"op": "list", "query": "æther"}))["items"][0]["id"],
        *first
    );
    assert_eq!(
        fixture.request(json!({"op":"historyManagement"}))["stats"][0]["bytes"],
        "Æther原文新内容".len()
    );

    let error = fixture
        .try_request(json!({"op": "editClip", "id": first, "title": "", "text": " "}))
        .unwrap_err();
    assert_eq!(error.code, "emptyClip");
    fixture.request(json!({"op": "editClip", "id": first, "title": " ", "text": null}));
    let cleared = fixture.request(json!({"op": "detail", "id": first}));
    assert!(cleared.get("title").is_none());
    assert_eq!(cleared["text"], "新内容");
}

#[test]
fn collection_copies_keep_originals_and_report_text_and_image_bytes() {
    let fixture = Fixture::new();
    let group = fixture.request(json!({"op": "saveCollection", "name": "收藏"}))["id"].clone();
    let empty = fixture.request(json!({"op": "saveCollection", "name": "空集合"}))["id"].clone();
    fixture.request(json!({"op": "saveSnippet", "title": "旧", "text": "未分类"}));
    fixture.save("text", false, vec![text(0, "保留\0原文")]);
    let text_id = fixture.entries()[0]["id"].clone();
    let text_copy = fixture
        .request(json!({"op": "addClipToCollection", "id": text_id, "collectionId": group}))["id"]
        .clone();

    let original = fixture.dir.path().join("original.png");
    let thumb = fixture.dir.path().join("thumbnail.jpg");
    let original_bytes = vec![0xc3; TRANSFER_BUFFER * 2 + 29];
    fs::write(&original, &original_bytes).unwrap();
    fs::write(&thumb, b"thumbnail").unwrap();
    fixture.save(
        "photo",
        false,
        vec![json!({
            "ordinal": 0, "kind": "image", "path": original, "thumbnailPath": thumb,
            "uti": "public.png", "width": 10, "height": 20,
        })],
    );
    let photo_id = fixture.entries()[0]["id"].clone();
    fixture.request(json!({"op": "editClip", "id": photo_id, "title": "旅途"}));
    let photo_copy = fixture
        .request(json!({"op": "addClipToCollection", "id": photo_id, "collectionId": group}))["id"]
        .clone();
    fixture.request(json!({"op": "saveSnippet", "id": photo_copy, "title": "照片", "text": "", "collectionId": group}));
    fixture.request(json!({"op": "clear"}));

    let snippets = fixture.request(json!({"op": "snippets", "collectionId": group}));
    assert_eq!(snippets["items"][0]["title"], "照片");
    assert_eq!(snippets["items"][0]["kind"], "image");
    assert_eq!(snippets["items"][1]["kind"], "text");
    assert_eq!(
        fixture.request(json!({"op": "snippet", "id": text_copy}))["text"],
        "保留\0原文"
    );

    let copied = fixture.dir.path().join("copy.png");
    let copied_thumb = fixture.dir.path().join("copy-thumb.jpg");
    assert_eq!(
        fixture.request(json!({"op": "snippetImage", "id": photo_copy, "path": copied}))["uti"],
        "public.png"
    );
    assert_eq!(
        fixture.request(json!({"op": "snippetThumbnail", "id": photo_copy, "path": copied_thumb}))
            ["uti"],
        "public.jpeg"
    );
    assert_eq!(fs::read(copied).unwrap(), original_bytes);
    assert_eq!(fs::read(copied_thumb).unwrap(), b"thumbnail");

    let group_bytes = "保留\0原文照片thumbnail".len() + original_bytes.len();
    let ungrouped_bytes = "旧未分类".len();
    assert_eq!(
        fixture.request(json!({"op": "collectionStorage"})),
        json!({
            "count": 3,
            "bytes": group_bytes + ungrouped_bytes,
            "collections": [
                {"id": null, "name": "未分类", "count": 1, "bytes": ungrouped_bytes},
                {"id": group, "name": "收藏", "count": 2, "bytes": group_bytes},
                {"id": empty, "name": "空集合", "count": 0, "bytes": 0},
            ],
        })
    );
}

#[test]
fn schema_six_archives_merge_before_syncing_edited_history_and_collection_images() {
    let first = Fixture::new();
    let second = Fixture::new();
    let group = first.request(json!({"op": "saveCollection", "name": "旅行"}))["id"].clone();
    first.save("text", false, vec![text(0, "原文")]);
    let original = first.dir.path().join("photo.png");
    fs::write(&original, b"photo").unwrap();
    first.save("photo", false, vec![json!({
        "ordinal": 0, "kind": "image", "path": original, "uti": "public.png", "width": 10, "height": 20,
    })]);
    let new_schema = first.dir.path().join("older.sqlite");
    first.request(json!({"op": "cloudExport", "path": new_schema}));
    let old_schema = CString::new(new_schema.as_os_str().as_bytes()).unwrap();
    remove_schema_v7(&Database::open(&old_schema, false).unwrap());
    second.request(json!({"op": "cloudMerge", "path": new_schema}));

    let group_on_second = &second.request(json!({"op": "collections"}))["items"][0]["id"];
    let entries = second.entries();
    let photo = &entries[0]["id"];
    let text = &entries[1]["id"];
    second.request(json!({"op": "editClip", "id": text, "title": "新标题", "text": "新内容"}));
    second.request(
        json!({"op": "addClipToCollection", "id": photo, "collectionId": group_on_second}),
    );
    second.request(json!({"op": "delete", "id": photo}));
    let newer = second.dir.path().join("newer.sqlite");
    second.request(json!({"op": "cloudExport", "path": newer}));
    first.request(json!({"op": "cloudMerge", "path": newer}));

    let entries = first.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["title"], "新标题");
    assert_eq!(entries[0]["preview"], "新内容");
    let snippets = first.request(json!({"op": "snippets", "collectionId": group}));
    assert_eq!(snippets["items"][0]["kind"], "image");
    let exported = first.dir.path().join("replica-photo.png");
    first
        .request(json!({"op": "snippetImage", "id": snippets["items"][0]["id"], "path": exported}));
    assert_eq!(fs::read(exported).unwrap(), b"photo");
}

#[test]
fn searches_snippets_by_title_and_body_and_clears_only_the_selected_group() {
    let fixture = Fixture::new();
    for name in ["工作", "旅行"] {
        fixture.request(json!({ "op": "saveCollection", "name": name }));
    }
    let collections = fixture.request(json!({ "op": "collections" }));
    let work = &collections["items"][0]["id"];
    let travel = &collections["items"][1]["id"];
    fixture.request(json!({
        "op": "saveSnippet", "collectionId": work, "title": "Work",
        "text": "常用回复"
    }));
    fixture.request(json!({
        "op": "saveSnippet", "collectionId": travel, "title": "Address",
        "text": "WORK trip"
    }));
    for (keyword, group, expected) in [
        ("work", Json::Null, 2),
        ("work", work.clone(), 1),
        ("address", work.clone(), 0),
        ("回复", work.clone(), 1),
    ] {
        let result =
            fixture.request(json!({ "op": "snippets", "collectionId": group, "query": keyword }));
        assert_eq!(result["items"].as_array().unwrap().len(), expected);
    }
    fixture.save("local-clip", false, vec![text(0, "keep history")]);
    fixture
        .request(json!({ "op": "clearSnippets", "group": { "kind": "collection", "id": work } }));
    assert_eq!(
        fixture.request(json!({ "op": "snippets" }))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        fixture.request(json!({ "op": "collections" }))["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(fixture.entries().len(), 1);
}
