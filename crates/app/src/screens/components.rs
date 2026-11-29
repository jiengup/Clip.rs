use super::*;

pub fn list(value: &Value, key: &str) -> Vec<Value> {
    value[key].as_array().cloned().unwrap_or_default()
}

pub fn string(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

// Share the Native Shell layout and theme used by the original screens.
pub trait Classes: Element {
    fn classes(self, classes: &str) -> Self {
        self.app_class(Some(SharedString::from(classes.to_owned())))
    }
}
impl<T: Element> Classes for T {}

pub fn icon(name: impl IntoReactive<Value>, classes: &str) -> NativeView {
    native("CollectionIcon").prop("icon", name).classes(classes)
}

pub fn large_title(title: impl IntoReactive<SharedString>) -> Text {
    text(title)
        .classes("min-w-0 flex-1 font-bold text-foreground")
        .role(AccessibilityRole::Header)
        .style_with(move |s| s.text_size(px(34.0 * font_scale())))
}

pub fn glass_button(icon: &str, label: &str, id: &str, press: impl Fn() + 'static) -> NativeView {
    native("NativeMenuButton")
        .classes("h-12 w-12 shrink-0")
        .prop("icon", json!(icon))
        .prop("label", json!(label))
        .test_id(id)
        .on_native_event(move |_: &NativeEvent| press())
}

pub fn menu(
    symbol: &str,
    title: &str,
    id: &str,
    items: impl IntoReactive<Value>,
    select: impl Fn(&str) + 'static,
) -> NativeView {
    native("NativeMenuButton")
        .classes("h-12 w-12 shrink-0")
        .prop("icon", json!(symbol))
        .prop("label", json!(title))
        .prop("items", items)
        .test_id(id)
        .on_native_event(move |event: &NativeEvent| {
            if let Some(id) = event.data["id"].as_str() {
                select(id);
            }
        })
}

pub fn back_header(
    title: impl IntoReactive<SharedString>,
    large: bool,
    back: impl Fn() + 'static,
) -> View {
    let header = view()
        .classes("min-h-12 flex-row items-center gap-3 px-5 pb-3 pt-3")
        .child(glass_button("chevron.left", tr("返回"), "go-back", back));
    if large {
        header.child(large_title(title))
    } else {
        header.child(
            text(title)
                .classes("flex-1 text-2xl font-bold text-foreground")
                .role(AccessibilityRole::Header),
        )
    }
}

pub fn search(label: &'static str, id: &str, query: Signal<String>) -> View {
    view()
        .classes("min-h-11 flex-row items-center gap-2 rounded-2xl bg-muted pl-3")
        .child(icon(json!("magnifyingglass"), "h-4 w-4 shrink-0").prop("tint", json!("secondary")))
        .child(
            nsh_core::element::input()
                .classes("min-h-11 flex-1 pr-3 text-base text-foreground")
                .label(label)
                .placeholder(label)
                .test_id(id)
                .value(query)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .return_key_type(ReturnKeyType::Search)
                .on_change(move |value: &str| query.set(value.to_owned())),
        )
        .child(when(
            move || !query.get().is_empty(),
            move || {
                view()
                    .classes("h-11 w-11 items-center justify-center")
                    .role(AccessibilityRole::Button)
                    .label(tr("清除搜索"))
                    .on_press(move || query.set(String::new()))
                    .child(
                        icon(json!("xmark.circle.fill"), "h-4 w-4")
                            .prop("tint", json!("secondary")),
                    )
            },
        ))
}

pub fn input_field(
    label: &str,
    placeholder: &str,
    value: Signal<String>,
    multiline: bool,
) -> Input {
    nsh_core::element::input()
        .classes(if multiline {
            "min-h-[140px] rounded-xl bg-card px-4 py-2 text-base text-foreground"
        } else {
            "min-h-12 rounded-xl bg-card px-4 text-base text-foreground"
        })
        .label(label.to_owned())
        .placeholder(placeholder.to_owned())
        .multiline(multiline)
        .value(value)
        .on_change(move |text: &str| value.set(text.to_owned()))
}

#[derive(Clone, Copy)]
pub enum Tone {
    Normal,
    Primary,
    Danger,
}

pub fn action_button(
    title: impl Into<SharedString>,
    tone: Tone,
    disabled: impl IntoReactive<bool>,
    id: &str,
    press: impl Fn() + 'static,
) -> View {
    let title = title.into();
    view()
        .classes(match tone {
            Tone::Primary => "min-h-11 flex-row items-center justify-center gap-2 rounded-xl bg-primary px-4 py-2.5 active:opacity-70 disabled:opacity-50",
            _ => "min-h-11 flex-row items-center justify-center gap-2 rounded-xl bg-muted px-4 py-2.5 active:opacity-70 disabled:opacity-50",
        })
        .role(AccessibilityRole::Button).label(title.clone())
        .disabled(disabled).test_id(id).on_press(press)
        .child(text(title).classes(match tone {
            Tone::Primary => "text-sm font-semibold text-primary-foreground",
            Tone::Danger => "text-sm font-semibold text-destructive",
            Tone::Normal => "text-sm font-semibold text-foreground",
        }))
}

pub fn empty_state(
    symbol: &'static str,
    title: &'static str,
    description: Option<&'static str>,
) -> View {
    view()
        .classes("flex-1 items-center justify-center gap-3 px-8 pb-20")
        .child(icon(json!(symbol), "h-9 w-9").prop("tint", json!("secondary")))
        .child(text(title).classes("text-center text-xl font-semibold text-foreground"))
        .child(description.map(|description| {
            text(description).classes("text-center text-sm text-muted-foreground")
        }))
}

pub fn cancel_delete(
    title: impl Into<SharedString>,
    message: &'static str,
) -> impl Future<Output = bool> {
    let answer = nsh_base::alert_dialog()
        .title(title)
        .description(message)
        .action_sheet()
        .cancel("cancel", tr("取消"))
        .destructive("delete", tr("删除"))
        .show();
    async move {
        answer
            .await
            .is_ok_and(|result| result.action.as_deref() == Some("delete"))
    }
}

pub fn clip_image(id: &str, snippet: bool, thumbnail: bool, classes: &str) -> NativeView {
    native("ClipboardImage")
        .classes(classes)
        .prop("clipID", json!(id))
        .prop("snippet", json!(snippet))
        .prop("thumbnail", json!(thumbnail))
}
