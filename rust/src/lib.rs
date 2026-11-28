mod history;
mod import;
mod sqlite;

use crate::history::History;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;

#[derive(Debug, Serialize)]
struct Error {
    code: &'static str,
    message: String,
}

impl Error {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<sqlite::Error> for Error {
    fn from(error: sqlite::Error) -> Self {
        let code = match error.code & 0xff {
            5 | 6 => "busy",
            8 => "readOnly",
            13 => "insufficientSpace",
            14 => "notReady",
            18 => "tooLarge",
            _ => "storage",
        };
        Self::new(code, error.message)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        let code = match error.kind() {
            std::io::ErrorKind::StorageFull => "insufficientSpace",
            _ => "io",
        };
        Self::new(code, error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::new("invalidRequest", error.to_string())
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    Image,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Keyboard,
    App,
    Share,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::App => "app",
            Self::Share => "share",
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
enum ImportItem {
    Text {
        ordinal: i64,
        text: String,
    },
    Image {
        ordinal: i64,
        path: PathBuf,
        thumbnail_path: Option<PathBuf>,
        uti: String,
        width: i64,
        height: i64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Request {
    State,
    List {
        kind: Option<Kind>,
        query: Option<String>,
        before: Option<i64>,
        limit: Option<usize>,
    },
    Detail {
        id: i64,
    },
    Thumbnail {
        id: i64,
        path: PathBuf,
    },
    ExportImage {
        id: i64,
        path: PathBuf,
        max_bytes: Option<usize>,
    },
    Save {
        batch_id: String,
        epoch: i64,
        source: Source,
        automatic: bool,
        items: Vec<ImportItem>,
    },
    Delete {
        id: i64,
    },
    Clear,
    Settings {
        keyboard_capture: Option<bool>,
        app_capture: Option<bool>,
    },
}

impl Request {
    fn writes_db(&self) -> bool {
        matches!(
            self,
            Self::Save { .. } | Self::Delete { .. } | Self::Clear | Self::Settings { .. }
        )
    }
}

fn execute(path: &CStr, read_only: bool, request: Request) -> Result<Json> {
    if read_only && request.writes_db() {
        return Err(Error::new(
            "readOnly",
            "this history connection is read-only",
        ));
    }
    let history = History::open(path, read_only)?;
    match request {
        Request::State => Ok(json!(history.state()?)),
        Request::List {
            kind,
            query,
            before,
            limit,
        } => history.list(kind, query, before, limit.unwrap_or(30)),
        Request::Detail { id } => Ok(json!(history.detail(id)?)),
        Request::Thumbnail { id, path } => history.output_image(id, &path, true, None),
        Request::ExportImage {
            id,
            path,
            max_bytes,
        } => history.output_image(id, &path, false, max_bytes),
        Request::Save {
            batch_id,
            epoch,
            source,
            automatic,
            items,
        } => history.save(&batch_id, epoch, source, automatic, items),
        Request::Delete { id } => Ok(json!(history.delete(id)?)),
        Request::Clear => Ok(json!(history.clear()?)),
        Request::Settings {
            keyboard_capture,
            app_capture,
        } => Ok(json!(history.settings(keyboard_capture, app_capture)?)),
    }
}

/// Execute the supplied request and return an owned JSON string.
///
/// # Safety
///
/// Both arguments must point to valid NUL-terminated strings for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clip_core_call(
    db_path: *const c_char,
    read_only: bool,
    request_json: *const c_char,
) -> *mut c_char {
    let db_path = unsafe { CStr::from_ptr(db_path) };
    let request_json = unsafe { CStr::from_ptr(request_json) };
    let result = serde_json::from_slice(request_json.to_bytes())
        .map_err(Error::from)
        .and_then(|request| execute(db_path, read_only, request));
    let envelope = match result {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": error }),
    };
    CString::new(envelope.to_string())
        .expect("JSON escapes embedded NULs")
        .into_raw()
}

/// Release a string returned by `clip_core_call`.
///
/// # Safety
///
/// The argument must be an owned, previously unfreed response from `clip_core_call`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clip_core_free(response: *mut c_char) {
    drop(unsafe { CString::from_raw(response) });
}

#[cfg(test)]
mod tests;
