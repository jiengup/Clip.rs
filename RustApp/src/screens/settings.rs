use super::*;
use nsh_base::{SheetEvent, alert_dialog, collapsible, sheet};

const PERMISSIONS: [(&str, &str, &str, &str); 2] = [
    (
        "keyboard",
        "keyboardFullAccess",
        "允许完全访问",
        "系统设置 → App → Clip History → 键盘，打开「允许完全访问」。",
    ),
    (
        "paste",
        "pasteFromOtherApps",
        "从其他 App 粘贴",
        "系统设置 → App → Clip History → 从其他 App 粘贴，选择「允许」。",
    ),
];
const SCOPES: [(&str, &str); 5] = [
    ("all", "全部"),
    ("day", "一天以前"),
    ("week", "一周以前"),
    ("month", "一个月以前"),
    ("year", "一年以前"),
];

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    Records,
    Days,
}

impl Rule {
    fn field(self) -> &'static str {
        match self {
            Self::Records => "maxRecords",
            Self::Days => "maxDays",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Records => "最多保留条数",
            Self::Days => "最多保留天数",
        }
    }
    fn presets(self) -> &'static [i64] {
        match self {
            Self::Records => &[50, 100, 250, 500, 1000],
            Self::Days => &[1, 7, 30, 90, 365],
        }
    }
    fn format(self, value: i64) -> String {
        format!(
            "{} {}",
            grouped(value),
            if self == Self::Records { "条" } else { "天" }
        )
    }
}

#[derive(Clone)]
struct Settings {
    ctx: AppContext,
    prefs: Signal<Value>,
    permissions: Signal<Value>,
    management: Signal<Value>,
    storage: Signal<Value>,
    custom: Signal<Option<Rule>>,
    custom_value: Signal<String>,
    busy: Signal<bool>,
    owner: Owner,
    cloud_pending: Signal<Option<bool>>,
}

impl Settings {
    fn new(ctx: AppContext) -> Self {
        Self {
            ctx,
            prefs: signal(Value::Null),
            permissions: signal(Value::Null),
            management: signal(Value::Null),
            storage: signal(Value::Null),
            custom: signal(None),
            custom_value: signal(String::new()),
            busy: signal(false),
            owner: Owner::current(),
            cloud_pending: signal(None),
        }
    }

    fn read(&self, method: &'static str, target: Signal<Value>) {
        let ctx = self.ctx.clone();
        spawn(async move {
            if let Some(value) = ctx.get(method, json!({})).await {
                target.set(value);
            }
        });
    }

    fn retention(&self, rule: Rule) -> Option<i64> {
        self.management
            .with(|state| state["retention"][rule.field()].as_i64())
    }

    fn update_retention(&self, rule: Rule, value: Option<i64>) {
        if self.busy.get_untracked() {
            return;
        }
        let settings = self.clone();
        self.busy.set(true);
        let task = async move {
            let mut rules = settings.management.get_untracked()["retention"].clone();
            let previous = rules[rule.field()].as_i64();
            if value != previous
                && !rules.is_null()
                && (!value.is_some_and(|next| next < previous.unwrap_or(i64::MAX))
                    || cancel_delete("应用保留规则？", "超出新上限的历史会立即删除。").await)
            {
                rules[rule.field()] = json!(value);
                if settings.ctx.get("history.retention", rules).await.is_some() {
                    settings.reload_storage();
                    settings.ctx.info("保留规则已保存。");
                }
            }
            settings.busy.set(false);
        };
        self.owner.run(|| spawn(task));
    }

    fn reload_storage(&self) {
        self.read("history.management", self.management);
        self.read("collections.storage", self.storage);
    }

    fn clear(&self, key: String, name: String, history: bool) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        let settings = self.clone();
        spawn(async move {
            let all = key == "all";
            let (title, description, method, args, message) = match (history, all) {
                (true, true) => (
                    "清空历史？".into(),
                    "删除的历史无法恢复。集合内容会保留。",
                    "history.clear",
                    json!({}),
                    "历史已清空。".into(),
                ),
                (true, false) => (
                    format!("清理「{name}」的历史？"),
                    "删除的历史无法恢复。集合内容会保留。",
                    "history.clean",
                    json!({"scope": key}),
                    "已清理所选范围。".into(),
                ),
                (false, true) => (
                    "清空所有集合内容？".into(),
                    "集合及其图标会保留。删除的内容无法恢复。",
                    "collections.clear",
                    json!({"group": key}),
                    "已清空所有集合内容。".into(),
                ),
                (false, false) => (
                    format!("清空「{name}」？"),
                    "集合及其图标会保留。删除的内容无法恢复。",
                    "collections.clear",
                    json!({"group": key}),
                    format!("「{name}」已清空。"),
                ),
            };
            if cancel_delete(title, description).await
                && settings.ctx.get(method, args).await.is_some()
            {
                settings.reload_storage();
                settings.ctx.info(message);
            }
            settings.busy.set(false);
        });
    }

    fn cloud_toggle(&self, enabled: bool) {
        if self.cloud_pending.get_untracked().is_some() {
            return;
        }
        self.cloud_pending.set(Some(enabled));
        let settings = self.clone();
        spawn(async move {
            let confirmed = !enabled || alert_dialog().title("开启 iCloud 存储？")
                .description("已保存的历史和集合将上传到你账户的 iCloud Drive，并与其他已开启的设备同步。")
                .action_sheet().cancel("cancel", "取消").action("enable", "开启").show().await
                .is_ok_and(|result| result.action.as_deref() == Some("enable"));
            if confirmed
                && let Some(value) = settings
                    .ctx
                    .get("cloud.update", json!({"enabled": enabled}))
                    .await
            {
                settings.ctx.cloud.set(value);
            }
            settings.cloud_pending.set(None);
        });
    }
}

pub fn build(ctx: AppContext) -> impl IntoElement {
    let model = Settings::new(ctx);
    let data = model.clone();
    effect(move || {
        data.ctx.version.get();
        data.reload_storage();
    });
    let perms = model.clone();
    effect(move || {
        perms.ctx.permissions_changed.get();
        perms.read("permissions.read", perms.permissions);
    });
    model.read("settings.read", model.prefs);
    model.read("cloud.read", model.ctx.cloud);
    let custom = model.custom;
    let sheet_model = model.clone();
    view()
        .classes("flex-1 bg-background")
        .child(
            scroll().classes("flex-1").child(
                view()
                    .classes("gap-6 px-5 pb-[88px] pt-3")
                    .child(
                        view()
                            .classes("min-h-12 flex-row items-center")
                            .child(large_title("设置")),
                    )
                    .child(permissions(&model))
                    .child(capture(&model))
                    .child(card(
                        "历史保留",
                        view()
                            .child(retention(&model, Rule::Records))
                            .child(divider())
                            .child(retention(&model, Rule::Days)),
                    ))
                    .child(storage(&model)),
            ),
        )
        .child(
            sheet()
                .open(move || Some(custom.get().is_some()))
                .close_on_swipe(true)
                .popup_class(Some(SharedString::from("rounded-t-3xl bg-card p-5")))
                .backdrop_class(Some(SharedString::from("bg-black/30")))
                .on_open_change(move |event: &SheetEvent| {
                    if matches!(event, SheetEvent::OpenChange(false, _)) { custom.set(None); }
                })
                .child(when(move || custom.get().is_some(), move || {
                    let form = sheet_model.clone();
                    let value = form.custom_value;
                    let title = move || SharedString::from(custom.get().map(Rule::name).unwrap_or_default());
                    view().classes("gap-4")
                        .child(text(title).classes("text-xl font-semibold text-foreground").role(AccessibilityRole::Header))
                        .child(input_field("自定义保留值", "输入正整数", value, false)
                            .classes("min-h-12 rounded-xl bg-muted px-4 text-base text-foreground")
                            .keyboard_type(KeyboardType::Number))
                        .child(view().classes("flex-row justify-end gap-2")
                            .child(action_button("取消", Tone::Normal, false, "retention-cancel", move || custom.set(None)))
                            .child(action_button("应用", Tone::Primary, move || positive(value.get()).is_none(),
                                "retention-apply", move || {
                                    if let (Some(rule), Some(number)) = (custom.get_untracked(), positive(value.get_untracked())) {
                                        custom.set(None);
                                        form.update_retention(rule, Some(number));
                                    }
                                })))
                }))
        )
}

fn positive(input: String) -> Option<i64> {
    let input = input.trim();
    input
        .bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| input.parse::<i64>().ok())
        .flatten()
        .filter(|n| *n > 0)
}

fn card(title: &'static str, body: impl IntoElement) -> View {
    view()
        .classes("gap-2.5")
        .child(
            text(title)
                .classes("px-1 font-semibold text-foreground")
                .role(AccessibilityRole::Header)
                .style_with(move |s| s.text_size(px(22.0 * font_scale()))),
        )
        .child(
            view()
                .classes("overflow-hidden rounded-2xl bg-card")
                .child(body),
        )
}

fn divider() -> View {
    view().classes("mx-4 h-px bg-border")
}

fn dot(color: impl IntoReactive<AdaptiveColor>) -> View {
    view().classes("h-2 w-2 shrink-0 rounded-full").bg(color)
}

fn permission_label(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "已授予",
        Some(false) => "未授予",
        None => "待验证",
    }
}

fn permissions(model: &Settings) -> View {
    let rows = PERMISSIONS
        .into_iter()
        .enumerate()
        .map(|(n, (key, field, title, instructions))| {
            let state = model.permissions;
            let ctx = model.ctx.clone();
            let status = move || permission_label(state.with(|state| state[field].as_bool()));
            view().child((n != 0).then(divider)).child(
                view()
                    .classes("min-h-16 gap-1.5 px-4 py-3.5 active:bg-muted")
                    .role(AccessibilityRole::Button)
                    .test_id(&format!("permission-{key}"))
                    .label(move || SharedString::from(format!("{title}，{}", status())))
                    .on_press(move || {
                        let ctx = ctx.clone();
                        spawn(async move {
                            ctx.get("permissions.open", json!({"permission": key}))
                                .await;
                        });
                    })
                    .child(
                        view()
                            .classes("min-h-6 flex-row items-center gap-2")
                            .child(dot(move || {
                                match state.with(|state| state[field].as_bool()) {
                                    Some(true) => AdaptiveColor::rgb(0x16a34a, 0x30d158),
                                    Some(false) => AdaptiveColor::rgb(0xef4444, 0xff453a),
                                    None => AdaptiveColor::rgb(0xeab308, 0xffd60a),
                                }
                            }))
                            .child(text(title).classes(
                                "min-w-0 flex-1 text-base font-medium text-card-foreground",
                            ))
                            .child(
                                text(move || SharedString::from(status()))
                                    .classes("text-sm text-muted-foreground"),
                            )
                            .child(
                                icon(json!("chevron.right"), "h-3 w-3")
                                    .prop("tint", json!("secondary")),
                            ),
                    )
                    .child(text(instructions).classes("pl-4 text-xs text-muted-foreground")),
            )
        });
    card("权限", view().children(rows))
}

fn toggle(
    label: &'static str,
    checked: impl IntoReactive<Value>,
    disabled: impl IntoReactive<Value>,
    change: impl Fn(bool) + 'static,
) -> NativeView {
    native("NativeSwitch")
        .classes("h-8 w-[52px] shrink-0")
        .prop("label", json!(label))
        .prop("checked", checked)
        .prop("disabled", disabled)
        .on_native_event(move |event: &NativeEvent| {
            if let Some(checked) = event.data["checked"].as_bool() {
                change(checked);
            }
        })
}

fn capture(model: &Settings) -> View {
    let prefs = model.prefs;
    let busy = model.busy;
    let capture = model.clone();
    let row = move |field: &'static str, title, description| {
        let change = capture.clone();
        view()
            .classes("min-h-16 flex-row items-center gap-4 px-4 py-3")
            .child(
                view()
                    .classes("min-w-0 flex-1 gap-1")
                    .child(text(title).classes("text-base font-medium text-card-foreground"))
                    .child(text(description).classes("text-xs text-muted-foreground")),
            )
            .child(toggle(
                title,
                move || prefs.with(|prefs| prefs[field].clone()),
                move || json!(busy.get()),
                move |checked| {
                    let change = change.clone();
                    spawn(async move {
                        if let Some(value) = change
                            .ctx
                            .get("settings.update", json!({field: checked}))
                            .await
                        {
                            prefs.set(value);
                        }
                    });
                },
            ))
    };
    let reload = model.clone();
    card(
        "自动收录",
        view().child(
            when(
                move || prefs.with(Value::is_null),
                move || {
                    let reload = reload.clone();
                    view()
                        .classes("gap-2 px-4 py-3")
                        .child(
                            text("正在读取自动收录设置").classes("text-sm text-muted-foreground"),
                        )
                        .child(action_button(
                            "重新读取",
                            Tone::Normal,
                            busy,
                            "reload-capture",
                            move || reload.read("settings.read", prefs),
                        ))
                },
            )
            .otherwise(move || {
                view()
                    .child(row(
                        "keyboardAutoCapture",
                        "切到键盘时收录",
                        "收录当前剪贴板里的内容。",
                    ))
                    .child(divider())
                    .child(row(
                        "appAutoCapture",
                        "主 App 前台收录",
                        "Clip History 在前台时收录剪贴板里的内容。",
                    ))
            }),
        ),
    )
}

fn retention(model: &Settings, rule: Rule) -> View {
    let select = model.clone();
    let title = model.clone();
    let choices = model.clone();
    let management = model.management;
    let busy = model.busy;
    view().classes("min-h-12 flex-row items-center gap-2 px-4")
        .child(text(rule.name()).classes("min-w-0 flex-1 text-base text-card-foreground"))
        .child(menu("chevron.up.chevron.down", rule.name(), &format!("retention-{}", rule.field()), move || {
            let current = choices.retention(rule);
            let mut items = vec![json!({"id":"unlimited", "label":"不限", "selected": current.is_none()})];
            items.extend(rule.presets().iter().map(|&value| json!({
                "id": value.to_string(), "label": rule.format(value), "selected": current == Some(value)
            })));
            items.push(json!({"id":"custom","label":"自定义…","icon":"pencil",
                "selected": current.is_some_and(|value| !rule.presets().contains(&value))}));
            json!(items)
        }, move |chosen| {
            if chosen == "custom" {
                select.custom_value.set(select.retention(rule).map(|value| value.to_string()).unwrap_or_default());
                select.custom.set(Some(rule));
            } else {
                select.update_retention(rule, chosen.parse().ok());
            }
        }).classes("h-11 w-[116px] shrink-0")
            .prop("title", move || json!(title.retention(rule).map(|value| rule.format(value)).unwrap_or_else(|| "不限".into())))
            .prop("disabled", move || json!(busy.get() || management.with(Value::is_null))))
}

fn storage(model: &Settings) -> View {
    let cloud = model.ctx.cloud;
    let pending = model.cloud_pending;
    let toggle_cloud = model.clone();
    let cloud_switch = when(
        move || !cloud.with(Value::is_null),
        move || {
            let toggle_cloud = toggle_cloud.clone();
            toggle(
                "使用 iCloud 存储",
                move || {
                    json!(
                        pending
                            .get()
                            .unwrap_or_else(|| cloud.with(|status| status["enabled"] == true))
                    )
                },
                move || json!(pending.get().is_some()),
                move |enabled| toggle_cloud.cloud_toggle(enabled),
            )
        },
    )
    .otherwise(|| view().classes("h-8 w-[52px] shrink-0"));
    let cloud_row = view()
        .classes("gap-1 px-4 pb-3 pt-1")
        .child(
            view()
                .classes("min-h-11 flex-row items-center justify-between gap-4")
                .child(
                    text("使用 iCloud 存储")
                        .classes("flex-1 text-base font-medium text-card-foreground"),
                )
                .child(cloud_switch),
        )
        .child(
            view()
                .classes("flex-row items-center gap-2 pb-1")
                .child(dot(move || {
                    cloud.with(|state| {
                        if state["phase"] == "synced" {
                            AdaptiveColor::rgb(0x16a34a, 0x30d158)
                        } else if state["enabled"] == true {
                            AdaptiveColor::rgb(0xef4444, 0xff453a)
                        } else {
                            AdaptiveColor::rgb(0x616167, 0xaeaeb2)
                        }
                    })
                }))
                .child(
                    text(move || {
                        SharedString::from(cloud.with(|value| {
                            value["message"]
                                .as_str()
                                .unwrap_or("正在读取同步状态…")
                                .to_owned()
                        }))
                    })
                    .classes("flex-1 text-xs text-muted-foreground"),
                ),
        );
    card(
        "存储",
        view()
            .child(cloud_row)
            .child(divider())
            .child(usage_section(model, true))
            .child(divider())
            .child(usage_section(model, false)),
    )
}

fn usage_section(model: &Settings, history: bool) -> impl IntoElement {
    let open = signal(false);
    let data = if history {
        model.management
    } else {
        model.storage
    };
    let title = if history { "历史" } else { "集合" };
    let model = model.clone();
    collapsible().open(open).reveal(true)
        .content({
            let model = model.clone();
            view().classes("px-4 pb-2").child(dynamic(move || {
                let payload = data.get();
                if payload.is_null() {
                    let model = model.clone();
                    return view().child(action_button(if history { "重新读取历史统计" } else { "重新读取集合统计" },
                        Tone::Normal, false, "retry-storage", move || model.reload_storage()));
                }
                let rows = if history { list(&payload, "stats") }
                    else { std::iter::once(json!({"id":"all","name":"全部","count":payload["count"],"bytes":payload["bytes"]}))
                        .chain(list(&payload, "collections")).collect() };
                view().children(rows.into_iter().map(|item| usage_row(model.clone(), item, history)))
            }))
        })
        .child(view().classes("min-h-12 flex-row items-center gap-2.5 px-4 active:bg-muted")
            .test_id(if history { "storage-history" } else { "storage-collections" })
            .role(AccessibilityRole::Button).label(title).on_press(move || open.update(|open| *open = !*open))
            .child(text(title).classes("min-w-0 flex-1 font-medium text-card-foreground"))
            .child(text(move || SharedString::from(data.with(|data| {
                let usage = if history { &data["stats"][0] } else { data };
                usage_label(usage)
            }))).classes("text-sm text-muted-foreground"))
            .child(icon(move || json!(if open.get() { "chevron.down" } else { "chevron.right" }), "h-3 w-3").prop("tint", json!("secondary"))))
}

fn usage_row(model: Settings, item: Value, history: bool) -> View {
    let key = string(&item, if history { "scope" } else { "id" });
    let name = if history {
        SCOPES
            .iter()
            .find_map(|(scope, label)| (*scope == key).then_some(*label))
            .unwrap_or_default()
            .to_owned()
    } else {
        string(&item, "name")
    };
    let all = key == "all";
    let caption = match (history, all) {
        (true, true) => "清空历史",
        (true, false) => "清理",
        (false, true) => "清空全部",
        _ => "清空",
    };
    let id = if history {
        if all {
            "clear-history".to_owned()
        } else {
            format!("clean-{key}")
        }
    } else if all {
        "clear-collections".to_owned()
    } else {
        format!("clear-collection-{key}")
    };
    let no_items = item["count"].as_u64() == Some(0);
    let busy = model.busy;
    let clear_name = name.clone();
    view().classes("min-h-12 flex-row items-center gap-2 border-t border-border")
        .child(view().classes("min-w-0 flex-1 gap-0.5 py-2")
            .child(text(name).classes("text-sm font-medium text-card-foreground"))
            .child(text(usage_label(&item)).classes("text-xs text-muted-foreground")))
        .child(view().classes("min-h-11 min-w-11 items-center justify-center px-2 active:opacity-60 disabled:opacity-45")
            .role(AccessibilityRole::Button).label(caption).test_id(&id)
            .disabled(move || busy.get() || no_items)
            .on_press(move || model.clear(key.clone(), clear_name.clone(), history))
            .child(text(caption).classes("text-sm font-semibold text-destructive")))
}

fn grouped(value: i64) -> String {
    let number = value.to_string();
    let mut result = String::with_capacity(number.len() + number.len() / 3);
    for (index, character) in number.chars().enumerate() {
        if index > 0 && (number.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(character);
    }
    result
}

fn usage_label(usage: &Value) -> String {
    let (Some(count), Some(bytes)) = (usage["count"].as_i64(), usage["bytes"].as_i64()) else {
        return "—".into();
    };
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut amount = bytes as f64;
    let mut unit = 0;
    while amount >= 1024.0 && unit + 1 < units.len() {
        amount /= 1024.0;
        unit += 1;
    }
    let rounded = (amount * 10.0).round() / 10.0;
    let amount = if rounded.fract() == 0.0 {
        grouped(rounded as i64)
    } else {
        format!("{rounded:.1}")
    };
    format!("{} 条 · {amount} {}", grouped(count), units[unit])
}

pub fn date_label(milliseconds: i64) -> String {
    use objc2_foundation::{NSDate, NSDateFormatter, NSDateFormatterStyle, NSLocale, NSString};
    let formatter = NSDateFormatter::new();
    formatter.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(
        &NSString::from_str("zh_CN"),
    )));
    formatter.setDateStyle(NSDateFormatterStyle::MediumStyle);
    formatter.setTimeStyle(NSDateFormatterStyle::ShortStyle);
    formatter
        .stringFromDate(&NSDate::dateWithTimeIntervalSince1970(
            milliseconds as f64 / 1000.0,
        ))
        .to_string()
}
