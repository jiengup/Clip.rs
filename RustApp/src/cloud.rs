use crate::clipboard::on_main;
use crate::store::{Result, Store};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDate, NSFileCoordinator, NSFileCoordinatorReadingOptions,
    NSFileCoordinatorWritingOptions, NSFileManager, NSKeyedArchiver, NSMetadataItem,
    NSMetadataItemURLKey, NSMetadataQuery, NSMetadataQueryUbiquitousDocumentsScope, NSNumber,
    NSPredicate, NSString, NSURL, NSURLContentModificationDateKey,
    NSURLUbiquitousItemDownloadingErrorKey, NSURLUbiquitousItemDownloadingStatusCurrent,
    NSURLUbiquitousItemDownloadingStatusKey, NSURLUbiquitousItemHasUnresolvedConflictsKey,
    NSURLUbiquitousItemIsUploadedKey, NSURLUbiquitousItemIsUploadingKey,
    NSURLUbiquitousItemUploadingErrorKey, NSUserDefaults,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    ptr::NonNull,
};

const ENABLED: &str = "cloudHistory.enabled";
const ACCOUNT: &str = "cloudHistory.account";

thread_local! {
    static QUERY: RefCell<Option<Retained<NSMetadataQuery>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Waiting,
    Confirmed,
    Error(String),
}

#[derive(Default)]
pub struct Drive {
    published_generation: Option<i64>,
    imported: HashMap<PathBuf, f64>,
}

#[derive(Deserialize)]
struct Replica {
    device: String,
    generation: i64,
}

pub fn enabled() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(ENABLED))
}

pub fn set_enabled(enabled: bool) {
    let settings = NSUserDefaults::standardUserDefaults();
    settings.setBool_forKey(enabled, &NSString::from_str(ENABLED));
    if !enabled {
        settings.removeObjectForKey(&NSString::from_str(ACCOUNT));
        on_main(|| {
            QUERY.with(|query| {
                if let Some(query) = query.borrow_mut().take() {
                    query.stopQuery();
                }
            });
        });
    }
}

fn container_name() -> Option<Retained<NSString>> {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("ClipHistoryCloudContainer"))?
        .downcast::<NSString>()
        .ok()
}

pub fn configured() -> bool {
    container_name().is_some()
}

fn documents() -> Result<Retained<NSURL>> {
    let container = container_name().ok_or("此构建未配置 iCloud 容器。")?;
    let app_container = NSFileManager::defaultManager()
        .URLForUbiquityContainerIdentifier(Some(&container))
        .ok_or("iCloud Drive 不可用。请确认已登录并开启 iCloud Drive。")?;
    app_container
        .URLByAppendingPathComponent_isDirectory(&NSString::from_str("Documents"), true)
        .ok_or_else(|| "iCloud Documents 目录无效。".into())
}

fn account() -> Result<[u8; 32]> {
    let token = NSFileManager::defaultManager()
        .ubiquityIdentityToken()
        .ok_or("iCloud Drive 不可用。请确认已登录并开启 iCloud Drive。")?;
    // FileManager returns a token conforming to NSCoding.
    let archives = unsafe {
        NSKeyedArchiver::archivedDataWithRootObject_requiringSecureCoding_error(&token, false)
    }
    .map_err(|error| error.localizedDescription().to_string())?;
    Ok(Sha256::digest(archives.to_vec()).into())
}

fn check_account(expected: [u8; 32]) -> Result<()> {
    if !enabled() {
        return Err("iCloud 同步已关闭。".into());
    }
    if account()? != expected {
        return Err("iCloud 账户已更改。请关闭同步，再为新账户开启。".into());
    }
    Ok(())
}

fn discovered() -> (Vec<PathBuf>, bool) {
    on_main(|| {
        QUERY.with(|slot| {
            let mut slot = slot.borrow_mut();
            let query = slot.get_or_insert_with(|| {
                let query = NSMetadataQuery::new();
                // The recognised scope is an NSString constant provided by Foundation.
                unsafe {
                    query.setSearchScopes(&NSArray::from_slice(&[
                        &**NSMetadataQueryUbiquitousDocumentsScope as &AnyObject,
                    ]));
                }
                query.setPredicate(Some(&NSPredicate::predicateWithValue(true)));
                query.startQuery();
                query
            });
            query.disableUpdates();
            let paths = query
                .results()
                .iter()
                .filter_map(|item| item.downcast::<NSMetadataItem>().ok())
                .filter_map(|item| item.valueForAttribute(unsafe { NSMetadataItemURLKey }))
                .filter_map(|value| value.downcast::<NSURL>().ok())
                .filter_map(|url| url.path().map(|path| PathBuf::from(path.to_string())))
                .collect();
            let gathering = query.isGathering() || !query.isStarted();
            query.enableUpdates();
            (paths, gathering)
        })
    })
}

impl Drive {
    pub fn sync(&mut self, store: &Store) -> Result<(Status, bool)> {
        if !enabled() {
            *self = Self::default();
            return Ok((Status::Off, false));
        }
        let documents = documents()?;
        let account = account()?;
        let preferences = NSUserDefaults::standardUserDefaults();
        let account_key = NSString::from_str(ACCOUNT);
        if preferences
            .dataForKey(&account_key)
            .is_some_and(|previous| previous.to_vec() != account)
        {
            return Err("iCloud 账户已更改。请关闭同步，再为新账户开启。".into());
        }
        check_account(account)?;
        // NSData is a property-list value supported by UserDefaults.
        unsafe {
            preferences.setObject_forKey(Some(&NSData::with_bytes(&account)), &account_key);
        }

        let documents = path_of(&documents)?;
        std::fs::create_dir_all(&documents)?;
        let own: Replica = store.call(json!({"op": "cloudState"}))?;
        let own_path = documents.join(format!("replica-{}.cliphistory", own.device));
        let (paths, mut waiting) = discovered();
        let mut merged = false;
        for path in paths {
            if path == own_path || path.parent() != Some(documents.as_path()) || !is_replica(&path)
            {
                continue;
            }

            check_account(account)?;
            let url = file_url(&path);
            if !available(&url)? {
                waiting = true;
                continue;
            }
            let stamp = property::<NSDate>(&url, unsafe { NSURLContentModificationDateKey })?
                .map(|date| date.timeIntervalSince1970());
            if stamp.is_some_and(|stamp| self.imported.get(&path) == Some(&stamp)) {
                continue;
            }

            let staging = tempfile::tempdir()?;
            let snapshot = staging.path().join("incoming.sqlite");
            coordinate(&url, false, |source| {
                std::fs::copy(source, &snapshot)?;
                Ok(())
            })?;
            check_account(account)?;
            store.update(json!({"op": "cloudMerge", "path": snapshot}))?;
            merged = true;
            if let Some(stamp) = stamp {
                self.imported.insert(path, stamp);
            }
        }

        let url = file_url(&own_path);
        if self.published_generation != Some(own.generation) || !own_path.exists() {
            if own_path.exists() && !available(&url)? {
                return Ok((Status::Waiting, merged));
            }
            let staging = tempfile::tempdir()?;
            let snapshot = staging.path().join("outgoing.sqlite");
            let written: Replica = store.call(json!({"op": "cloudExport", "path": snapshot}))?;
            check_account(account)?;
            coordinate(&url, true, |destination| {
                let parent = destination.parent().ok_or("iCloud 快照目录无效。")?;
                let mut next = tempfile::NamedTempFile::new_in(parent)?;
                std::io::copy(&mut std::fs::File::open(&snapshot)?, next.as_file_mut())?;
                check_account(account)?;
                next.persist(destination)?;
                Ok(())
            })?;
            self.published_generation = Some(written.generation);
            return Ok((Status::Waiting, merged));
        }

        check_account(account)?;
        check_download_error(&url)?;
        if property::<objc2_foundation::NSError>(&url, unsafe {
            NSURLUbiquitousItemUploadingErrorKey
        })?
        .is_some()
        {
            return Err("iCloud 上传失败，稍后重试。".into());
        }
        let complete = property::<NSNumber>(&url, unsafe { NSURLUbiquitousItemIsUploadedKey })?
            .is_some_and(|value| value.boolValue());
        let uploading = property::<NSNumber>(&url, unsafe { NSURLUbiquitousItemIsUploadingKey })?
            .is_some_and(|value| value.boolValue());
        Ok((
            if complete && !uploading && !waiting {
                Status::Confirmed
            } else {
                Status::Waiting
            },
            merged,
        ))
    }
}

fn path_of(url: &NSURL) -> Result<PathBuf> {
    Ok(PathBuf::from(
        url.path().ok_or("iCloud 文件路径无效。")?.to_string(),
    ))
}

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn is_replica(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("replica-"))
        .and_then(|name| name.strip_suffix(".cliphistory"))
        .is_some_and(|id| {
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

fn property<T: objc2::DowncastTarget>(url: &NSURL, key: &NSString) -> Result<Option<Retained<T>>> {
    let mut value: Option<Retained<AnyObject>> = None;
    // The URL property key determines the object type, which is checked on downcast.
    unsafe { url.getResourceValue_forKey_error(&mut value, key) }
        .map_err(|error| error.localizedDescription().to_string())?;
    Ok(value.and_then(|value| value.downcast::<T>().ok()))
}

fn check_download_error(url: &NSURL) -> Result<()> {
    if property::<NSNumber>(url, unsafe { NSURLUbiquitousItemHasUnresolvedConflictsKey })?
        .is_some_and(|value| value.boolValue())
    {
        return Err("iCloud 同步文件发生冲突。".into());
    }
    if property::<objc2_foundation::NSError>(url, unsafe {
        NSURLUbiquitousItemDownloadingErrorKey
    })?
    .is_some()
    {
        return Err("iCloud 下载失败，稍后重试。".into());
    }
    Ok(())
}

fn available(url: &NSURL) -> Result<bool> {
    check_download_error(url)?;
    let status = property::<NSString>(url, unsafe { NSURLUbiquitousItemDownloadingStatusKey })?;
    if status.as_deref() == Some(unsafe { NSURLUbiquitousItemDownloadingStatusCurrent }) {
        return Ok(true);
    }
    NSFileManager::defaultManager()
        .startDownloadingUbiquitousItemAtURL_error(url)
        .map_err(|error| error.localizedDescription().to_string())?;
    Ok(false)
}

fn coordinate(url: &NSURL, writing: bool, access: impl Fn(&Path) -> Result<()>) -> Result<()> {
    let result = RefCell::new(None);
    let accessor = RcBlock::new(|url: NonNull<NSURL>| {
        // FileCoordinator only calls the accessor while its URL is alive.
        result.replace(Some(
            path_of(unsafe { url.as_ref() }).and_then(|path| access(&path)),
        ));
    });
    let coordinator = NSFileCoordinator::new();
    let mut error = None;
    if writing {
        coordinator.coordinateWritingItemAtURL_options_error_byAccessor(
            url,
            NSFileCoordinatorWritingOptions::ForReplacing,
            Some(&mut error),
            &accessor,
        );
    } else {
        coordinator.coordinateReadingItemAtURL_options_error_byAccessor(
            url,
            NSFileCoordinatorReadingOptions::empty(),
            Some(&mut error),
            &accessor,
        );
    }
    if let Some(error) = error {
        return Err(error.localizedDescription().to_string().into());
    }
    drop(accessor);
    result.into_inner().ok_or("iCloud 文件暂不可用。")?
}
