use crate::{
    clipboard, cloud, native,
    permissions::Permission,
    store::{ClipboardItem, Result, Store},
};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use nsh_platform_ios::{AppView, SurfaceOptions};
use objc2::{
    ClassType, MainThreadMarker, MainThreadOnly, define_class,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol},
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSProcessInfo, NSString, NSTimer};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationState, UIResponder, UIScene,
    UISceneConfiguration, UISceneConnectionOptions, UISceneDelegate, UISceneSession,
    UIViewController, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ptr::NonNull,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

struct Scene {
    _window: Retained<UIWindow>,
    _app: AppView,
    timer: Retained<NSTimer>,
}

impl Drop for Scene {
    fn drop(&mut self) {
        self.timer.invalidate();
    }
}

thread_local! {
    static SCENE: RefCell<Option<Scene>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[name = "ClipHistoryAppDelegate"]
    #[thread_kind = MainThreadOnly]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}
    unsafe impl UIApplicationDelegate for AppDelegate {
        #[unsafe(method_id(application:configurationForConnectingSceneSession:options:))]
        fn configure(
            &self,
            _: &UIApplication,
            session: &UISceneSession,
            _: &UISceneConnectionOptions,
        ) -> Retained<UISceneConfiguration> {
            let config = UISceneConfiguration::initWithName_sessionRole(
                UISceneConfiguration::alloc(self.mtm()),
                None,
                &session.role(),
            );
            // UIKit instantiates the delegate class for this window scene.
            unsafe {
                config.setDelegateClass(Some(SceneDelegate::class()));
            }
            config
        }
    }
);

define_class!(
    #[unsafe(super(UIResponder, NSObject))]
    #[name = "ClipHistorySceneDelegate"]
    #[thread_kind = MainThreadOnly]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}
    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connect(&self, scene: &UIScene, _: &UISceneSession, _: &UISceneConnectionOptions) {
            if let Some(window_scene) = scene.downcast_ref::<UIWindowScene>() {
                match connect(self.mtm(), window_scene) {
                    Ok(scene) => SCENE.with(|current| current.replace(Some(scene))),
                    Err(error) => {
                        eprintln!("Clip History: {error}");
                        None
                    }
                };
            }
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn disconnect(&self, _: &UIScene) {
            SCENE.with(|current| current.replace(None));
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

pub fn run() {
    let mtm = MainThreadMarker::new().expect("UIKit requires the main thread");
    let name = AppDelegate::class()
        .name()
        .to_str()
        .expect("UTF-8 application class");
    UIApplication::main(None, Some(&NSString::from_str(name)), mtm);
}

fn connect(mtm: MainThreadMarker, scene: &UIWindowScene) -> Result<Scene> {
    let store = Store::open_shared()?;
    let app = AppView::new(mtm, CGRect::ZERO, SurfaceOptions::default());
    let service = Arc::new(Service::new(store.clone()));
    native::register(&app, store, {
        let service = Arc::downgrade(&service);
        move |result, failed| {
            if let Some(service) = service.upgrade() {
                service.finish_capture(result, failed);
            }
        }
    });
    app.set_error_handler(|error| eprintln!("Native Shell: {error}"));
    let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
    let controller = UIViewController::new(mtm);
    controller.setView(Some(app.view()));
    window.setRootViewController(Some(&controller));
    window.makeKeyAndVisible();
    app.run(crate::screens::root(service.clone()));

    let tick = RcBlock::new(move |_: NonNull<NSTimer>| service.schedule_tick());
    // The sendable block schedules work onto the host's serial worker.
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.8, true, &tick) };
    Ok(Scene {
        _window: window,
        _app: app,
        timer,
    })
}

struct Observation {
    active: bool,
    last_revision: Option<isize>,
    last_version: Option<i64>,
    cloud_tick: u8,
}

pub struct Service {
    store: Store,
    events: tokio::sync::broadcast::Sender<(&'static str, Value)>,
    work: DispatchRetained<DispatchQueue>,
    cloud_work: DispatchRetained<DispatchQueue>,
    observation: Mutex<Observation>,
    ticking: AtomicBool,
    syncing: AtomicBool,
    drive: Mutex<cloud::Drive>,
    cloud_status: Mutex<cloud::Status>,
}

impl Service {
    fn new(store: Store) -> Self {
        Self {
            store,
            events: tokio::sync::broadcast::channel(32).0,
            work: DispatchQueue::new("clip-history.store", None),
            cloud_work: DispatchQueue::new("clip-history.icloud", None),
            observation: Mutex::new(Observation {
                active: false,
                last_revision: None,
                last_version: None,
                cloud_tick: 0,
            }),
            ticking: AtomicBool::new(false),
            syncing: AtomicBool::new(false),
            drive: Mutex::new(cloud::Drive::default()),
            cloud_status: Mutex::new(if cloud::enabled() {
                cloud::Status::Waiting
            } else {
                cloud::Status::Off
            }),
        }
    }

    fn send(&self, name: &'static str, payload: Value) {
        let _ = self.events.send((name, payload));
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<(&'static str, Value)> {
        self.events.subscribe()
    }

    pub async fn request(self: &Arc<Self>, method: &'static str, args: Value) -> Result<Value> {
        let service = self.clone();
        let (send, receive) = tokio::sync::oneshot::channel();
        self.work.exec_async(move || {
            let _ = send.send(service.call(method, &args));
        });
        receive.await?
    }

    fn schedule_tick(self: &Arc<Self>) {
        if self.ticking.swap(true, Ordering::AcqRel) {
            return;
        }
        let service = self.clone();
        self.work.exec_async(move || {
            service.tick();
            service.ticking.store(false, Ordering::Release);
        });
    }

    fn tick(self: &Arc<Self>) {
        let active = clipboard::on_main(|| {
            let mtm = MainThreadMarker::new().expect("UIKit main queue");
            UIApplication::sharedApplication(mtm).applicationState() == UIApplicationState::Active
        });
        let (became_active, cloud_due) = {
            let mut previous = self.observation.lock().unwrap();
            let became_active = active && !previous.active;
            previous.active = active;
            previous.cloud_tick = (previous.cloud_tick + 1) % 8;
            (became_active, became_active || previous.cloud_tick == 0)
        };
        if !active {
            return;
        }
        if became_active {
            self.send("app.active", json!({}));
            let _ = self.store.update(json!({"op": "maintainHistory"}));
        }
        self.publish_version();
        if self
            .store
            .call::<Value>(json!({"op": "state"}))
            .is_ok_and(|data| data["appCapture"] == true)
        {
            let revision = clipboard::change_count();
            let should_read = {
                let mut state = self.observation.lock().unwrap();
                state.last_revision.replace(revision) != Some(revision)
            };
            if should_read && let Some(item) = clipboard::read() {
                Permission::AutomaticPaste.observe(true);
                if let Ok(epoch) = self.store.epoch() {
                    let saved = self.store.save(vec![item], epoch, true, true);
                    if saved.as_ref().is_ok_and(|saved| *saved > 0) {
                        self.finish_capture(saved, 0);
                    }
                }
            }
        }
        if cloud_due && cloud::enabled() && !self.syncing.swap(true, Ordering::AcqRel) {
            let service = self.clone();
            self.cloud_work.exec_async(move || {
                let result = service.drive.lock().unwrap().sync(&service.store);
                if cloud::enabled() {
                    let status = match result {
                        Ok((status, _)) => status,
                        Err(error) => cloud::Status::Error(error.to_string()),
                    };
                    service.set_cloud(status);
                } else {
                    *service.drive.lock().unwrap() = cloud::Drive::default();
                }
                service.syncing.store(false, Ordering::Release);
            });
        }
    }

    fn cloud_fields(&self) -> Value {
        let status = self.cloud_status.lock().unwrap().clone();
        let (phase, message) = match &status {
            cloud::Status::Off => ("off", "仅存储在此设备。"),
            cloud::Status::Waiting => ("syncing", "正在等待 iCloud 同步…"),
            cloud::Status::Confirmed => ("synced", "iCloud 同步已确认。"),
            cloud::Status::Error(error) => ("failed", error.as_str()),
        };
        json!({"enabled": cloud::enabled(), "phase": phase, "message": message})
    }

    fn set_cloud(&self, status: cloud::Status) {
        let mut current = self.cloud_status.lock().unwrap();
        if *current == status {
            return;
        }
        *current = status;
        drop(current);
        self.send("cloud.changed", self.cloud_fields());
    }

    fn publish_version(&self) {
        if let Ok(version) = self.store.version() {
            let mut state = self.observation.lock().unwrap();
            if state.last_version.replace(version) != Some(version) {
                self.send("history.changed", json!({"version": version}));
            }
        }
    }

    fn finish_capture(&self, result: Result<usize>, failed: usize) {
        self.publish_version();
        let (level, message) = match result {
            Ok(0) if failed == 0 => ("info", "没有新增条目。".to_owned()),
            Ok(saved) if failed > 0 => ("error", format!("已保存 {saved} 项，{failed} 项未保存。")),
            Ok(saved) => ("info", format!("已保存 {saved} 项。")),
            Err(error) => ("error", error.to_string()),
        };
        self.send(
            "capture.status",
            json!({"level": level, "message": message}),
        );
    }

    fn call(&self, method: &str, args: &Value) -> Result<Value> {
        let id = || numeric_id(&args["id"]).ok_or("无法读取该条目。");
        let text = |name: &str| args[name].as_str().unwrap_or_default();
        let operation = match method {
            "history.list" => {
                let kind = args["filter"]
                    .as_str()
                    .filter(|kind| matches!(*kind, "text" | "image"));
                let mut page: Value = self.store.call(json!({"op":"list", "kind": kind, "query": text("query"), "before": numeric_id(&args["beforeID"]), "limit": args["limit"]}))?;
                page["nextBeforeID"] = to_string_id(&page["nextCursor"]);
                normalize_list(&mut page, true);
                return Ok(page);
            }
            "history.detail" => {
                let mut entry = self.store.call(json!({"op":"detail", "id": id()?}))?;
                normalize_entry(&mut entry, true);
                return Ok(entry);
            }
            "history.management" => {
                let mut value: Value = self.store.call(json!({"op":"historyManagement"}))?;
                value["allocatedBytes"] = self.store.allocated_bytes().into();
                return Ok(value);
            }
            "history.copy" | "snippets.copy" => {
                return self.copy_item(id()?, method == "snippets.copy", text("format") == "png");
            }
            "history.edit" => {
                json!({"op":"editClip", "id":id()?, "title":text("title"), "text":args["text"]})
            }
            "history.addToCollection" => {
                json!({"op":"addClipToCollection", "id":id()?, "collectionId":numeric_id(&args["collectionId"]).ok_or("无法读取该集合。")?})
            }
            "history.delete" => json!({"op":"delete", "id":id()?}),
            "history.clear" => json!({"op":"clear"}),
            "history.retention" => {
                json!({"op":"setRetention", "maxRecords":args["maxRecords"], "maxDays":args["maxDays"]})
            }
            "history.clean" => json!({"op":"cleanHistory", "scope": args["scope"]}),
            "snippets.list" => {
                let mut page: Value = self.store.call(json!({"op":"snippets", "before":numeric_id(&args["before"]), "collectionId":numeric_id(&args["collectionId"]), "query":text("query")}))?;
                page["next"] = to_string_id(&page["nextCursor"]);
                normalize_list(&mut page, false);
                return Ok(page);
            }
            "snippets.detail" => {
                let mut entry = self.store.call(json!({"op":"snippet", "id":id()?}))?;
                normalize_entry(&mut entry, false);
                entry["collectionId"] = to_string_id(&entry["collectionId"]);
                return Ok(entry);
            }
            "snippets.save" => {
                json!({"op":"saveSnippet", "id":numeric_id(&args["id"]), "title":text("title"), "text":text("text"), "collectionId":numeric_id(&args["collectionId"])})
            }
            "snippets.delete" => json!({"op":"deleteSnippet", "id":id()?}),
            "collections.list" => {
                let mut value = self.store.call(json!({"op":"collections"}))?;
                normalize_list(&mut value, false);
                return Ok(value);
            }
            "collections.storage" => {
                let mut storage: Value = self.store.call(json!({"op":"collectionStorage"}))?;
                for item in storage["collections"].as_array_mut().into_iter().flatten() {
                    item["id"] = item["id"]
                        .as_i64()
                        .map_or(json!("ungrouped"), |id| json!(id.to_string()));
                }
                return Ok(storage);
            }
            "collections.symbols" => return Ok(json!({"names": available_symbols()})),
            "collections.save" => {
                let icon = args["icon"].as_str().map(str::trim);
                if let Some(icon) = icon
                    && !native::valid_icon(icon)
                {
                    return Err("请选择预设图标，或输入一个 emoji。".into());
                }
                json!({"op":"saveCollection", "id":numeric_id(&args["id"]), "name":text("name"), "icon":icon})
            }
            "collections.delete" => json!({"op":"deleteCollection", "id":id()?}),
            "collections.clear" => {
                let group = match text("group") {
                    scope @ ("all" | "ungrouped") => json!({"kind":scope}),
                    group => json!({"kind":"collection", "id":group.parse::<i64>()?}),
                };
                json!({"op":"clearSnippets", "group":group})
            }
            "cloud.read" => return Ok(self.cloud_fields()),
            "cloud.update" => {
                let enabled = args["enabled"] == true;
                cloud::set_enabled(enabled);
                self.observation.lock().unwrap().cloud_tick = 7;
                if !enabled && !self.syncing.load(Ordering::Acquire) {
                    *self.drive.lock().unwrap() = cloud::Drive::default();
                }
                self.set_cloud(if !enabled {
                    cloud::Status::Off
                } else if cloud::configured() {
                    cloud::Status::Waiting
                } else {
                    cloud::Status::Error("此构建未配置 iCloud 容器。".into())
                });
                return Ok(self.cloud_fields());
            }
            "settings.read" | "settings.update" => {
                let state: Value = self.store.call(json!({"op":"settings", "appCapture":args["appAutoCapture"], "keyboardCapture":args["keyboardAutoCapture"]}))?;
                return Ok(
                    json!({"keyboardAutoCapture": state["keyboardCapture"], "appAutoCapture": state["appCapture"]}),
                );
            }
            "permissions.read" => {
                return Ok(json!({
                    "keyboardFullAccess": Permission::Keyboard.verified().then_some(true),
                    "pasteFromOtherApps": Permission::AutomaticPaste.verified().then_some(true),
                }));
            }
            "app.openSettings" | "permissions.open" => {
                clipboard::on_main(|| {
                    let mtm = MainThreadMarker::new().expect("UIKit main queue");
                    let app = UIApplication::sharedApplication(mtm);
                    let url = objc2_foundation::NSURL::URLWithString(&NSString::from_str(
                        "app-settings:",
                    ))
                    .expect("system settings URL");
                    // Public UIApplication Settings URL and an empty options dictionary.
                    unsafe {
                        app.openURL_options_completionHandler(
                            &url,
                            &objc2_foundation::NSDictionary::new(),
                            None,
                        );
                    }
                });
                if method == "permissions.open" {
                    Permission::Keyboard.observe(false);
                    Permission::AutomaticPaste.observe(false);
                    self.send("permissions.changed", json!({}));
                }
                return Ok(json!({"opened": true}));
            }
            _ => return Err("无法识别的操作。".into()),
        };
        let result = self.store.call(operation)?;
        if method == "history.clear" || (method == "history.clean" && text("scope") == "all") {
            self.observation.lock().unwrap().last_revision = Some(clipboard::change_count());
        }
        self.publish_version();
        Ok(result)
    }

    fn copy_item(&self, id: i64, snippet: bool, png: bool) -> Result<Value> {
        let op = if snippet { "snippet" } else { "detail" };
        let item: Value = self.store.call(json!({"op":op, "id":id}))?;
        let epoch = self.store.epoch()?;
        let (revision, item) = if item["kind"] == "image" {
            let (bytes, uti) = self.store.image(id, snippet, false)?;
            let (bytes, uti) = if png {
                (clipboard::convert_png(&bytes)?, "public.png".into())
            } else {
                (bytes, uti)
            };
            let entry = clipboard::image_item(bytes.clone(), &uti).ok_or("无法解码图像。")?;
            (clipboard::write_image(bytes, uti), entry)
        } else {
            let text = item["text"].as_str().ok_or("无法读取该文本。")?.to_owned();
            (
                clipboard::write_text(text.clone()),
                ClipboardItem::Text(text),
            )
        };
        self.observation.lock().unwrap().last_revision = Some(revision);
        self.store.save(vec![item], epoch, false, true)?;
        self.publish_version();
        Ok(json!({"copied": true}))
    }
}

fn numeric_id(value: &Value) -> Option<i64> {
    value.as_str()?.parse().ok()
}
fn to_string_id(value: &Value) -> Value {
    value
        .as_i64()
        .map_or(Value::Null, |id| json!(id.to_string()))
}
fn normalize_list(page: &mut Value, history: bool) {
    for row in page["items"].as_array_mut().into_iter().flatten() {
        normalize_entry(row, history);
    }
}
fn normalize_entry(entry: &mut Value, history: bool) {
    entry["id"] = to_string_id(&entry["id"]);
    if history {
        entry["savedAt"] = (entry["savedAt"].as_i64().unwrap_or_default() * 1000).into();
    }
}

fn available_symbols() -> &'static [String] {
    static SYMBOLS: OnceLock<Vec<String>> = OnceLock::new();
    SYMBOLS.get_or_init(|| {
        let os = NSProcessInfo::processInfo().operatingSystemVersion();
        let releases: BTreeMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../../Apple/App/CollectionSymbols.json"))
                .expect("SF Symbols catalog JSON");
        let mut names = Vec::new();
        for (release, entries) in releases {
            let mut parts = release
                .split('.')
                .filter_map(|part| part.parse::<isize>().ok());
            let minimum = (
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
                parts.next().unwrap_or_default(),
            );
            if (os.majorVersion, os.minorVersion, os.patchVersion) >= minimum {
                names.extend(entries);
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    })
}
