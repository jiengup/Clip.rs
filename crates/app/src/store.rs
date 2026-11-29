use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::path::PathBuf;
#[cfg(target_os = "ios")]
use crate::i18n::tr;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    read_only: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Image,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: i64,
    pub kind: Kind,
    pub preview: String,
    pub title: Option<String>,
    pub text: Option<String>,
    pub saved_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<i64>,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Ok(Self {
            path,
            read_only: false,
        })
    }

    #[cfg(target_os = "ios")]
    pub fn open_default() -> Result<Self> {
        // Re-signed development builds may not carry the App Group entitlement.
        // The main app can still keep its history in its own container.
        let directory = group_directory().unwrap_or_else(|| {
            eprintln!("Clip.rs: App Group unavailable; using the app container for history");
            PathBuf::from(objc2_foundation::NSHomeDirectory().to_string())
                .join("Library/Application Support/Clip.rs")
        });
        Self::open(directory.join("History/history.sqlite"))
    }

    #[cfg(target_os = "ios")]
    pub fn open_shared() -> Result<Self> {
        Self::open_shared_with_access(true)
    }

    #[cfg(target_os = "ios")]
    pub fn open_shared_with_access(writable: bool) -> Result<Self> {
        let group = group_directory().ok_or(
            tr("无法访问共享记录：当前签名无法使用 App Group。请重新签名主 App 和扩展。"),
        )?;
        let path = group.join("History/history.sqlite");
        if writable {
            Self::open(path)
        } else {
            Ok(Self {
                path,
                read_only: true,
            })
        }
    }

    #[cfg(target_os = "ios")]
    pub fn allocated_bytes(&self) -> u64 {
        use std::os::unix::fs::MetadataExt;
        ["", "-wal", "-shm"]
            .iter()
            .filter_map(|suffix| {
                let mut path = self.path.as_os_str().to_os_string();
                path.push(suffix);
                std::fs::metadata(path).ok()
            })
            .map(|metadata| metadata.blocks() * 512)
            .sum()
    }

    pub fn call<T: DeserializeOwned>(&self, operation: Value) -> Result<T> {
        Ok(clip_history_core::request(
            &self.path,
            self.read_only,
            operation,
        )?)
    }

    pub fn history(
        &self,
        kind: Option<Kind>,
        query: &str,
        before: Option<i64>,
    ) -> Result<Page<Clip>> {
        self.call(
            json!({"op": "list", "kind": kind, "query": query, "before": before, "limit": 30}),
        )
    }

    pub fn detail(&self, id: i64) -> Result<Clip> {
        self.call(json!({"op": "detail", "id": id}))
    }
}

#[derive(Deserialize)]
pub struct ImageInfo {
    pub uti: String,
}

#[cfg(target_os = "ios")]
pub fn app_group() -> Option<objc2::rc::Retained<objc2_foundation::NSString>> {
    use objc2_foundation::{NSBundle, NSString};
    let configured = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("ClipHistoryAppGroup"))?
        .downcast::<NSString>()
        .ok()?;
    // SideStore may suffix the App Group when it re-signs an IPA. Use the
    // identifier granted to this process rather than the original plist value.
    if let Some(actual) = signed_app_group(&configured.to_string()) {
        return Some(NSString::from_str(&actual));
    }
    Some(configured)
}

#[cfg(target_os = "ios")]
fn signed_app_group(configured: &str) -> Option<String> {
    use objc2_core_foundation::{CFArray, CFString, CFType, CFRetained};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        fn SecTaskCreateFromSelf(allocator: *const c_void) -> *mut c_void;
        fn SecTaskCopyValueForEntitlement(
            task: *const c_void,
            entitlement: *const c_void,
            error: *mut *mut c_void,
        ) -> *mut c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(value: *const c_void);
    }

    let task = NonNull::new(unsafe { SecTaskCreateFromSelf(std::ptr::null()) })?;
    let key = CFString::from_static_str("com.apple.security.application-groups");
    let value = unsafe {
        SecTaskCopyValueForEntitlement(
            task.as_ptr(),
            (&*key as *const CFString).cast(),
            std::ptr::null_mut(),
        )
    };
    unsafe { CFRelease(task.as_ptr()) };
    let value = unsafe { CFRetained::<CFType>::from_raw(NonNull::new(value.cast())?) };
    let groups = value.downcast::<CFArray>().ok()?;
    // Entitlement arrays contain Core Foundation property-list values.
    let groups = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(groups) };
    for value in groups.iter() {
        if let Ok(group) = value.downcast::<CFString>() {
            let name = group.to_string();
            if name == configured || name.starts_with(&format!("{configured}.")) {
                return Some(name);
            }
        }
    }
    None
}

#[cfg(target_os = "ios")]
fn group_directory() -> Option<PathBuf> {
    use objc2_foundation::NSFileManager;
    let group = app_group()?;
    let directory = NSFileManager::defaultManager()
        .containerURLForSecurityApplicationGroupIdentifier(&group)?;
    Some(PathBuf::from(directory.path()?.to_string()))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub icon: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub preview: String,
    pub text: Option<String>,
    pub collection_id: Option<i64>,
}

#[derive(Deserialize)]
struct Version {
    version: i64,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub keyboard_capture: bool,
    pub app_capture: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardItem {
    Text(String),
    Image {
        bytes: Vec<u8>,
        thumbnail: Option<Vec<u8>>,
        uti: String,
        width: u32,
        height: u32,
    },
}

impl Store {
    pub fn collections(&self) -> Result<Vec<Collection>> {
        #[derive(Deserialize)]
        struct Collections {
            items: Vec<Collection>,
        }
        Ok(self
            .call::<Collections>(json!({"op": "collections"}))?
            .items)
    }

    pub fn snippets(
        &self,
        collection: Option<i64>,
        query: &str,
        before: Option<i64>,
    ) -> Result<Page<Snippet>> {
        self.call(
            json!({"op": "snippets", "collectionId": collection, "query": query, "before": before}),
        )
    }

    pub fn update(&self, operation: Value) -> Result<()> {
        self.call::<Value>(operation).map(|_| ())
    }

    pub fn version(&self) -> Result<i64> {
        self.call::<Version>(json!({"op": "state"}))
            .map(|state| state.version)
    }

    pub fn epoch(&self) -> Result<i64> {
        #[derive(Deserialize)]
        struct State {
            epoch: i64,
        }
        Ok(self.call::<State>(json!({"op": "state"}))?.epoch)
    }

    pub fn save(
        &self,
        items: Vec<ClipboardItem>,
        epoch: i64,
        automatic: bool,
        deduplicate_latest: bool,
    ) -> Result<usize> {
        self.save_from(items, epoch, "app", automatic, deduplicate_latest)
    }

    pub fn save_from(
        &self,
        entries: Vec<ClipboardItem>,
        epoch: i64,
        source: &str,
        automatic: bool,
        deduplicate_latest: bool,
    ) -> Result<usize> {
        #[derive(Deserialize)]
        struct Save {
            saved: usize,
        }
        let staging = tempfile::tempdir()?;
        let mut items = Vec::with_capacity(entries.len());
        for (ordinal, item) in entries.into_iter().enumerate() {
            let record = match item {
                ClipboardItem::Text(text) => {
                    json!({"ordinal": ordinal, "kind": "text", "text": text})
                }
                ClipboardItem::Image {
                    bytes,
                    thumbnail,
                    uti,
                    width,
                    height,
                } => {
                    let path = staging.path().join(format!("{ordinal}.original"));
                    std::fs::write(&path, bytes)?;
                    let thumbnail_path = if let Some(bytes) = thumbnail {
                        let path = staging.path().join(format!("{ordinal}.thumbnail"));
                        std::fs::write(&path, bytes)?;
                        Some(path)
                    } else {
                        None
                    };
                    json!({"ordinal": ordinal, "kind": "image", "path": path, "thumbnailPath": thumbnail_path,
                           "uti": uti, "width": width, "height": height})
                }
            };
            items.push(record);
        }

        let result: Save = self.call(json!({
            "op": "save", "batchId": uuid::Uuid::new_v4().to_string(), "epoch": epoch,
            "source": source, "automatic": automatic, "deduplicateLatest": deduplicate_latest, "items": items,
        }))?;
        Ok(result.saved)
    }

    pub fn image(&self, id: i64, snippet: bool, thumbnail: bool) -> Result<(Vec<u8>, String)> {
        self.image_limited(id, snippet, thumbnail, None)
    }

    pub fn image_limited(
        &self,
        id: i64,
        snippet: bool,
        thumbnail: bool,
        maximum: Option<usize>,
    ) -> Result<(Vec<u8>, String)> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("image");
        let op = match (snippet, thumbnail) {
            (false, false) => "exportImage",
            (false, true) => "thumbnail",
            (true, false) => "snippetImage",
            (true, true) => "snippetThumbnail",
        };
        let info =
            self.call::<ImageInfo>(json!({"op": op, "id": id, "path": path, "maxBytes": maximum}))?;
        Ok((std::fs::read(&path)?, info.uti))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_and_extensions_share_entries_and_deduplicate_the_latest_import() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let database = directory.path().join("History/history.sqlite");
        let app = Store::open(database.clone())?;
        let extension = Store::open(database)?;
        let epoch = app.epoch()?;
        let text = ClipboardItem::Text("跨 App 分享\n第二行".to_owned());

        assert_eq!(
            extension.save_from(vec![text.clone()], epoch, "share", false, true)?,
            1
        );
        assert_eq!(app.save(vec![text], epoch, false, true)?, 0);
        let page = app.history(Some(Kind::Text), "跨 App", None)?;
        assert_eq!(page.items.len(), 1);
        assert_eq!(
            app.detail(page.items[0].id)?.text.as_deref(),
            Some("跨 App 分享\n第二行")
        );
        assert_eq!(
            app.call::<Value>(json!({"op":"historyManagement"}))?["retention"]["maxRecords"],
            500
        );
        Ok(())
    }

    #[test]
    fn image_clip_can_be_moved_into_a_collection_and_exported() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let store = Store::open(directory.path().join("history.sqlite"))?;
        let bytes = vec![3, 8, 13, 21];
        let item = ClipboardItem::Image {
            bytes: bytes.clone(),
            thumbnail: Some(vec![2, 3]),
            uti: "public.png".into(),
            width: 47,
            height: 31,
        };
        store.save(vec![item], store.epoch()?, false, true)?;
        let row = store.history(Some(Kind::Image), "", None)?.items.remove(0);
        store.update(json!({"op": "saveCollection", "name": "图片", "icon": "📷"}))?;
        let group = store.collections()?.remove(0);
        store
            .update(json!({"op": "addClipToCollection", "id": row.id, "collectionId": group.id}))?;

        let snippet = store.snippets(Some(group.id), "", None)?.items.remove(0);
        assert_eq!(snippet.kind, Kind::Image);
        assert_eq!(
            store.image(snippet.id, true, false)?,
            (bytes, "public.png".into())
        );
        assert_eq!(store.image(snippet.id, true, true)?.0, vec![2, 3]);
        assert_eq!(
            store.call::<Value>(json!({"op":"collectionStorage"}))?["count"],
            1
        );

        store.update(
            json!({"op": "clearSnippets", "group": {"kind": "collection", "id": group.id}}),
        )?;
        assert!(store.snippets(Some(group.id), "", None)?.items.is_empty());
        assert_eq!(store.history(Some(Kind::Image), "", None)?.items.len(), 1);
        Ok(())
    }
}
