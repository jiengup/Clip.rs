mod collections;
mod components;
mod history;
mod settings;
mod symbol_groups;

use crate::host::Service;
use crate::i18n::{self, Language, tr};
use components::*;
use nsh_core::{
    element::{AnyValue, PropError, PropSpec, Root, TsTypes},
    prelude::*,
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

pub fn root(service: Arc<Service>) -> Root {
    let mut tokens = Tokens::default();
    for (name, light, dark) in [
        ("background", 0xf2f2f7, 0x000000),
        ("foreground", 0x1c1c1e, 0xf5f5f7),
        ("card", 0xffffff, 0x1c1c1e),
        ("card-foreground", 0x1c1c1e, 0xf5f5f7),
        ("muted", 0xe9e9ef, 0x2c2c2e),
        ("muted-foreground", 0x616167, 0xaeaeb2),
        ("primary", 0x0065ce, 0x0a84ff),
        ("primary-foreground", 0xffffff, 0x000000),
        ("accent", 0xe2eeff, 0x153450),
        ("border", 0xdedee5, 0x38383a),
        ("destructive", 0xc5221f, 0xff6961),
    ] {
        tokens.set_color(name, AdaptiveColor::rgb(light, dark));
    }
    Root::new::<App>(move || AppProps(Some(service.clone()))).tokens(tokens)
}

#[derive(Clone)]
struct AppProps(Option<Arc<Service>>);

impl PartialEq for AppProps {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Props for AppProps {
    fn spec(_: &mut TsTypes) -> Vec<PropSpec> {
        Vec::new()
    }
    fn initial() -> Self {
        Self(None)
    }
    fn set(&mut self, _: &str, _: Option<AnyValue>) -> Result<bool, PropError> {
        Ok(false)
    }
    fn set_slot(&mut self, _: &str, _: Option<Slot>) -> bool {
        false
    }
    fn set_children(&mut self, _: Children) -> bool {
        false
    }
}

struct App;

impl Component for App {
    type Props = AppProps;
    type Event = NoEvent;

    fn view(props: AppProps, _: Scope<NoEvent>) -> impl IntoElement {
        let service = props
            .0
            .expect("the iOS host supplies the clipboard service");
        let mut events = service.subscribe();
        let ctx = AppContext {
            service,
            version: signal(0),
            permissions_changed: signal(0),
            language: signal(i18n::refresh()),
            toast: signal(None),
            toast_revision: signal(0),
            opacity: animated_value(0.0),
            owner: Owner::current(),
        };
        let listener = ctx.clone();
        spawn(async move {
            loop {
                match events.recv().await {
                    Ok(("capture.status", data)) => {
                        listener.show(
                            data["message"].as_str().unwrap_or_default().to_owned(),
                            data["level"] == "error",
                        );
                    }
                    Ok(("history.changed", _))
                    | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        listener.version.update(|n| *n += 1)
                    }
                    Ok(("app.active" | "permissions.changed", _)) => {
                        listener.permissions_changed.update(|n| *n += 1);
                        listener.language.set(i18n::refresh());
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let tab = signal(0);
        let history_detail = signal(false);
        let history = history::HistoryScreen::new(ctx.clone(), history_detail);
        let collections = ctx.clone();
        let settings = ctx.clone();
        let toast = ctx.toast;
        let opacity = ctx.opacity;
        let language = ctx.language;
        let hide_tabs = move || tab.get() == 0 && history_detail.get();
        view().classes("flex-1 bg-background")
            .inset_padding(safe_area)
            .child(view().classes("relative flex-1")
                .child(when(move || tab.get() == 0, move || {
                    let history = history.clone();
                    dynamic(move || {
                        language.get();
                        history::build(history.clone())
                    })
                }))
                .child(when(move || tab.get() == 1, move || {
                    let collections = collections.clone();
                    dynamic(move || {
                        language.get();
                        collections::build(collections::CollectionsScreen::new(collections.clone()))
                    })
                }))
                .child(when(move || tab.get() == 2, move || {
                    let settings = settings.clone();
                    dynamic(move || {
                        language.get();
                        settings::build(settings.clone())
                    })
                }))
                .child(when(move || !hide_tabs(), move ||
                    view().classes("absolute bottom-0 left-0 right-0 h-[82px]")
                        .pointer_events(PointerEvents::BoxNone)
                        .child(native("NativeTabBar").classes("flex-1")
                            .prop("tabs", move || { language.get(); json!([
                                {"label":tr("历史"),"icon":"clock"},
                                {"label":tr("集合"),"icon":"folder"},
                                {"label":tr("设置"),"icon":"gearshape"}
                            ]) })
                            .prop("index", move || json!(tab.get()))
                            .on_native_event(move |event: &NativeEvent| {
                                if let Some(next) = event.data["index"].as_i64() { tab.set(next); }
                            }))
                ))
                .child(when(move || toast.get().is_some(), move ||
                    view().classes("absolute left-5 right-5")
                        .style_with(move |s| s.bottom(px(if hide_tabs() { 12.0 } else { 88.0 })))
                        .pointer_events(PointerEvents::None)
                        .bind_opacity(&opacity)
                        .child(dynamic(move || toast.get().map(|(message, error)|
                            view().classes("flex-row items-center gap-2 rounded-[22px] px-4 py-3")
                                .glass_effect(nsh_core::GlassEffect::Regular).backdrop_blur(px(22.0))
                                .child(icon(json!(if error { "exclamationmark.circle" } else { "info.circle" }), "h-4 w-4 shrink-0"))
                                .child(text(message).classes(if error { "flex-1 text-sm text-destructive" } else { "flex-1 text-sm text-foreground" }))
                        )))
                ))
            )
    }
}

#[derive(Clone)]
struct AppContext {
    service: Arc<Service>,
    version: Signal<u64>,
    permissions_changed: Signal<u64>,
    language: Signal<Language>,
    toast: Signal<Option<(String, bool)>>,
    toast_revision: Signal<u64>,
    opacity: AnimatedValue,
    owner: Owner,
}

impl AppContext {
    async fn get(&self, method: &'static str, args: Value) -> Option<Value> {
        match self.service.request(method, args).await {
            Ok(value) => Some(value),
            Err(error) => {
                self.show(error.to_string(), true);
                None
            }
        }
    }

    fn info(&self, message: impl Into<String>) {
        self.show(message.into(), false);
    }

    fn show(&self, message: String, error: bool) {
        let revision = self.toast_revision.get_untracked() + 1;
        self.toast_revision.set(revision);
        announce_for_accessibility(&message);
        self.toast.set(Some((message, error)));
        if reduce_motion() {
            self.opacity.set(1.0);
        } else {
            self.opacity.timing(1.0, 180.0, Easing::EaseOut);
        }
        let ctx = self.clone();
        self.owner.run(|| {
            spawn(async move {
                timer(Duration::from_secs(4)).await;
                if ctx.toast_revision.get_untracked() != revision {
                    return;
                }
                if reduce_motion() {
                    ctx.opacity.set(0.0);
                } else {
                    ctx.opacity.timing(0.0, 220.0, Easing::EaseIn).await;
                }
                if ctx.toast_revision.get_untracked() == revision {
                    ctx.toast.set(None);
                }
            })
        });
    }
}
