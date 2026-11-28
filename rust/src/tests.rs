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
}

fn text(ordinal: i64, value: &str) -> Json {
    json!({ "ordinal": ordinal, "kind": "text", "text": value })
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
