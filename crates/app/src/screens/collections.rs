use super::*;
use nsh_base::{nav_page, nav_stack};

const PRESETS: [[(&str, &str); 5]; 2] = [
    [
        ("folder", "文件夹"),
        ("star", "星标"),
        ("briefcase", "工作"),
        ("airplane", "旅行"),
        ("heart", "爱心"),
    ],
    [
        ("book", "书本"),
        ("house", "家"),
        ("cart", "购物车"),
        ("bookmark", "书签"),
        ("plus", "更多图标"),
    ],
];

#[derive(Clone, PartialEq)]
enum Route {
    Contents(String),
    Collection(Value),
    Snippet(Value),
    Symbols(Signal<String>, Signal<String>),
}

#[derive(Clone)]
pub struct CollectionsScreen {
    ctx: AppContext,
    rows: Signal<Vec<Value>>,
    routes: Signal<Vec<(u64, Route)>>,
    next_route: Signal<u64>,
    busy: Signal<bool>,
    owner: Owner,
    refreshing: Signal<bool>,
    failed: Signal<bool>,
}

impl CollectionsScreen {
    pub fn new(ctx: AppContext) -> Self {
        Self {
            ctx,
            rows: signal(Vec::new()),
            routes: signal(Vec::new()),
            next_route: signal(0),
            busy: signal(false),
            owner: Owner::current(),
            refreshing: signal(false),
            failed: signal(false),
        }
    }

    fn refresh(&self) {
        if self.refreshing.get_untracked() {
            return;
        }
        self.refreshing.set(true);
        let model = self.clone();
        spawn(async move {
            let data = model.ctx.get("collections.list", json!({})).await;
            if let Some(value) = data.as_ref() {
                model.rows.set(list(value, "items"));
            }
            model.failed.set(data.is_none());
            model.refreshing.set(false);
        });
    }

    fn push(&self, route: Route) {
        let key = self.next_route.get_untracked() + 1;
        self.next_route.set(key);
        self.routes.update(|routes| routes.push((key, route)));
    }

    fn pop(&self) {
        self.routes.update(|routes| {
            routes.pop();
        });
    }

    fn top_is(&self, key: u64) -> bool {
        self.routes
            .with_untracked(|routes| routes.last().is_some_and(|(id, _)| *id == key))
    }

    fn open_snippet(&self, id: String, from: u64) {
        let model = self.clone();
        spawn(async move {
            if let Some(item) = model.ctx.get("snippets.detail", json!({"id": id})).await
                && model.top_is(from)
            {
                model.push(Route::Snippet(item));
            }
        });
    }

    fn save(&self, method: &'static str, args: Value, key: u64, message: &'static str) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        let model = self.clone();
        let task = async move {
            if model.ctx.get(method, args).await.is_some() {
                if model.top_is(key) {
                    model.pop();
                }
                model.refresh();
                model.ctx.info(message);
            }
            model.busy.set(false);
        };
        self.owner.run(|| spawn(task));
    }

    fn delete(&self, id: String, collection: bool, key: u64) {
        if self.busy.get_untracked() {
            return;
        }
        self.busy.set(true);
        let model = self.clone();
        let task = async move {
            let (title, prompt, method, message) = if collection {
                (
                    tr("删除这个集合？"),
                    tr("其中的内容会保留在「全部内容」。"),
                    "collections.delete",
                    tr("集合已删除。"),
                )
            } else {
                (
                    tr("删除这条内容？"),
                    tr("删除后，将无法再从键盘的「集合」中粘贴。"),
                    "snippets.delete",
                    tr("内容已删除。"),
                )
            };
            if cancel_delete(title, prompt).await
                && model.ctx.get(method, json!({"id": id})).await.is_some()
            {
                if model.top_is(key) {
                    if collection {
                        model.routes.set(Vec::new());
                    } else {
                        model.pop();
                    }
                }
                model.refresh();
                model.ctx.info(message);
            }
            model.busy.set(false);
        };
        self.owner.run(|| spawn(task));
    }
}

pub fn build(model: CollectionsScreen) -> impl IntoElement {
    let refresh = model.clone();
    effect(move || {
        refresh.ctx.version.get();
        refresh.refresh();
    });
    let pages = model.routes;
    nav_stack()
        .classes("flex-1")
        .test_id("collections-stack")
        .child(
            nav_page()
                .key("collections")
                .header_visible(false)
                .child(index(model.clone())),
        )
        .child(each(
            pages,
            |(key, _)| *key,
            move |page, _| {
                let (key, route) = page.get();
                let back = model.clone();
                let body = match route {
                    Route::Contents(id) => contents(model.clone(), key, id),
                    Route::Collection(item) => collection_editor(model.clone(), key, item),
                    Route::Snippet(item) => snippet_editor(model.clone(), key, item),
                    Route::Symbols(selected, field) => symbols(model.clone(), selected, field),
                };
                nav_page()
                    .key(format!("collection-{key}"))
                    .header_visible(false)
                    .on_dismiss(move || {
                        if back.top_is(key) {
                            back.pop();
                        }
                    })
                    .child(body)
            },
        ))
}

fn header(
    title: impl IntoReactive<SharedString>,
    back: Option<NativeView>,
    trailing: Option<NativeView>,
    search_bar: Option<View>,
) -> View {
    view()
        .classes("gap-3 px-5 pb-3 pt-3")
        .child(
            view()
                .classes("min-h-12 flex-row items-center gap-3")
                .child(back)
                .child(large_title(title))
                .child(trailing),
        )
        .child(search_bar)
}

fn back_button(model: &CollectionsScreen) -> NativeView {
    let model = model.clone();
    glass_button("chevron.left", tr("返回"), "collections-back", move || {
        model.pop()
    })
}

fn menu_items(id: &str, index: bool) -> Value {
    let extra = if id.is_empty() {
        json!({"id":"new", "label":tr("新建集合"), "icon":"folder.badge.plus"})
    } else {
        json!({"id":"edit", "label":tr("编辑集合"), "icon":"pencil"})
    };
    let text = json!({"id":"text", "label":tr("添加常用文本"), "icon":"square.and.pencil"});
    if index {
        json!([extra, text])
    } else {
        json!([text, extra])
    }
}

fn index(model: CollectionsScreen) -> View {
    let query = signal(String::new());
    let rows = model.rows;
    let filtered = computed(move || {
        let search = query.get().trim().to_lowercase();
        std::iter::once(json!({"id":"", "name":tr("全部内容"), "icon":"tray.full"}))
            .chain(rows.get())
            .filter(|entry| {
                search.is_empty() || string(entry, "name").to_lowercase().contains(&search)
            })
            .collect::<Vec<_>>()
    });
    let create = model.clone();
    let open = model.clone();
    let retry = model.clone();
    let refresh = model.clone();
    let failed = model.failed;
    view()
        .classes("flex-1 bg-background")
        .child(header(
            tr("集合"),
            None,
            Some(menu(
                "plus",
                tr("新建"),
                "collections-add",
                menu_items("", true),
                move |id| {
                    create.push(if id == "new" {
                        Route::Collection(Value::Null)
                    } else {
                        Route::Snippet(Value::Null)
                    })
                },
            )),
            Some(search(tr("搜索集合"), "collections-search", query)),
        ))
        .child(
            virtual_list(
                move || filtered.get().len(),
                move |position| {
                    let open = open.clone();
                    dynamic(move || {
                        let entry = filtered.with(|items| items.get(position.index()).cloned());
                        let open = open.clone();
                        entry.map(|entry| collection_row(entry, open))
                    })
                },
            )
            .keys(move || {
                filtered.with(|items| {
                    items
                        .iter()
                        .map(|item| string(item, "id"))
                        .collect::<Vec<_>>()
                })
            })
            .estimated_item_size(px(64.0))
            .classes("flex-1")
            .test_id("collections-list")
            .content_padding_bottom(px(96.0))
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .refreshing(model.refreshing)
            .on_refresh(move || refresh.refresh())
            .empty(text(tr("没有匹配的集合")).classes("px-5 py-10 text-center text-muted-foreground"))
            .footer(when(failed, move || {
                let retry = retry.clone();
                action_button(
                    tr("重试"),
                    Tone::Normal,
                    false,
                    "retry-collections",
                    move || retry.refresh(),
                )
            })),
        )
}

fn collection_row(item: Value, model: CollectionsScreen) -> View {
    let name = string(&item, "name");
    let id = string(&item, "id");
    view().classes("mx-5 mb-2 min-h-14 flex-row items-center gap-3 rounded-2xl bg-card px-4 active:bg-accent")
        .role(AccessibilityRole::Button).label(name.clone())
        .on_press(move || model.push(Route::Contents(id.clone())))
        .child(icon(item["icon"].clone(), "h-6 w-6"))
        .child(text(name).classes("flex-1 text-base font-medium text-card-foreground").number_of_lines(1u32))
        .child(icon(json!("chevron.right"), "h-3 w-3 opacity-45"))
}

#[derive(Clone)]
struct Contents {
    model: CollectionsScreen,
    key: u64,
    collection: String,
    query: Signal<String>,
    rows: Signal<Vec<Value>>,
    cursor: Signal<Option<String>>,
    loading: Signal<bool>,
    refreshing: Signal<bool>,
    failed: Signal<bool>,
    revision: Signal<u64>,
}

impl Contents {
    fn load(&self, more: bool, refresh: bool, debounce: bool) {
        let before = if more {
            if self.loading.get_untracked() {
                return;
            }
            let Some(cursor) = self.cursor.get_untracked() else {
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let revision = self.revision.get_untracked() + 1;
        self.revision.set(revision);
        self.loading.set(true);
        self.refreshing.set(refresh);
        self.failed.set(false);
        let next = self.clone();
        spawn(async move {
            let query = next.query.get_untracked();
            if debounce && !query.is_empty() {
                timer(Duration::from_millis(150)).await;
                if next.revision.get_untracked() != revision {
                    return;
                }
            }
            let result = next
                .model
                .ctx
                .get(
                    "snippets.list",
                    json!({
                        "collectionId": next.collection, "query": query, "before": before,
                    }),
                )
                .await;
            if next.revision.get_untracked() != revision {
                return;
            }
            batch(|| {
                if let Some(result) = result {
                    let rows = list(&result, "items");
                    if more {
                        next.rows.update(|items| items.extend(rows));
                    } else {
                        next.rows.set(rows);
                    }
                    next.cursor
                        .set(result["next"].as_str().map(ToOwned::to_owned));
                } else {
                    next.failed.set(true);
                }
                next.loading.set(false);
                next.refreshing.set(false);
            });
        });
    }
}

fn contents(model: CollectionsScreen, key: u64, id: String) -> View {
    let page = Contents {
        model: model.clone(),
        key,
        collection: id.clone(),
        query: signal(String::new()),
        rows: signal(Vec::new()),
        cursor: signal(None),
        loading: signal(true),
        refreshing: signal(false),
        failed: signal(false),
        revision: signal(0),
    };
    let load = page.clone();
    effect(move || {
        load.query.get();
        load.model.ctx.version.get();
        load.load(false, false, true);
    });
    let choices = menu_items(&id, false);
    let selected_id = id.clone();
    let editor = model.clone();
    let rows = page.rows;
    let query = page.query;
    let row = page.clone();
    let more = page.clone();
    let retry = page.clone();
    let refresh = page.clone();
    let failed = page.failed;
    let loading = page.loading;
    let cursor = page.cursor;
    let collections = model.rows;
    view()
        .classes("flex-1 bg-background")
        .child(header(
            move || {
                SharedString::from(collections.with(|items| {
                    items
                        .iter()
                        .find(|item| item["id"].as_str() == Some(&selected_id))
                        .map_or_else(|| tr("全部内容").to_owned(), |item| string(item, "name"))
                }))
            },
            Some(back_button(&model)),
            Some(menu(
                "plus",
                tr("新建"),
                "collections-add",
                choices,
                move |choice| {
                    let route = match choice {
                        "new" => Route::Collection(Value::Null),
                        "edit" => {
                            let Some(collection) = editor.rows.with_untracked(|items| {
                                items
                                    .iter()
                                    .find(|item| item["id"].as_str() == Some(&id))
                                    .cloned()
                            }) else {
                                return;
                            };
                            Route::Collection(collection)
                        }
                        _ => Route::Snippet(json!({"collectionId": id})),
                    };
                    editor.push(route);
                },
            )),
            Some(search(tr("搜索集合内容"), "collections-search", query)),
        ))
        .child(
            virtual_list(
                move || rows.with(Vec::len),
                move |position| {
                    let row = row.clone();
                    dynamic(move || {
                        let row = row.clone();
                        rows.with(|items| items.get(position.index()).cloned())
                            .map(|entry| snippet_row(entry, row))
                    })
                },
            )
            .keys(move || {
                rows.with(|items| {
                    items
                        .iter()
                        .map(|item| string(item, "id"))
                        .collect::<Vec<_>>()
                })
            })
            .estimated_item_size(px(80.0))
            .classes("flex-1")
            .test_id("collection-contents")
            .content_padding_bottom(px(96.0))
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .refreshing(page.refreshing)
            .on_refresh(move || refresh.load(false, true, false))
            .on_load_more(move || more.load(true, false, false))
            .empty(when(
                move || !loading.get(),
                move || {
                    text(move || {
                        SharedString::from(if failed.get() {
                            tr("无法读取集合内容")
                        } else if query.with(|q| !q.is_empty()) {
                            tr("没有匹配的内容")
                        } else {
                            tr("还没有内容")
                        })
                    })
                    .classes("px-5 py-10 text-center text-muted-foreground")
                },
            ))
            .footer(when(
                move || failed.get() || cursor.get().is_some(),
                move || {
                    let retry = retry.clone();
                    dynamic(move || {
                        let retry = retry.clone();
                        action_button(
                            if failed.get() {
                                tr("重试")
                            } else {
                                tr("载入更多")
                            },
                            Tone::Normal,
                            loading,
                            "more-collection",
                            move || retry.load(!failed.get_untracked(), false, false),
                        )
                    })
                },
            )),
        )
}

fn snippet_row(item: Value, page: Contents) -> View {
    let id = string(&item, "id");
    let open_id = id.clone();
    let image = item["kind"] == "image";
    let raw_title = string(&item, "title");
    let title = if image && raw_title.is_empty() {
        tr("图片").into()
    } else {
        raw_title
    };
    let preview = string(&item, "preview");
    let name = if title.is_empty() {
        preview.clone()
    } else {
        title.clone()
    };
    let preview_style = if title.is_empty() {
        "text-base text-card-foreground"
    } else {
        "text-sm text-muted-foreground"
    };
    let copy = page.model.ctx.clone();
    view().classes("mx-5 mb-2 min-h-[72px] flex-row items-center gap-2 rounded-2xl bg-card pr-2")
        .child(view().classes("min-h-[72px] min-w-0 flex-1 flex-row items-center gap-3 rounded-2xl px-4 py-2.5 active:bg-accent")
            .role(AccessibilityRole::Button).label(name)
            .on_press(move || page.model.open_snippet(open_id.clone(), page.key))
            .child(image.then(|| clip_image(&id, true, true, "h-12 w-12 overflow-hidden rounded-xl bg-muted")))
            .child(view().classes("min-w-0 flex-1 gap-1")
                .child((!title.is_empty()).then(|| text(title).classes("text-base font-medium text-card-foreground").number_of_lines(1u32)))
                .child((!image).then(|| text(preview).classes(preview_style).number_of_lines(2u32)))))
        .child(view().classes("h-11 w-11 items-center justify-center rounded-full active:bg-accent")
            .role(AccessibilityRole::Button).label(if image { tr("复制图片") } else { tr("复制文字") })
            .child(icon(json!("doc.on.doc"), "h-5 w-5"))
            .on_press(move || {
                let copy = copy.clone();
                let id = id.clone();
                spawn(async move {
                    if copy.get("snippets.copy", json!({"id": id})).await.is_some() {
                        copy.info(if image { tr("图片已复制，在目标 App 中选择粘贴。") } else { tr("已复制。") });
                    }
                });
            }))
}

fn symbols_button(
    name: &str,
    label: &str,
    selected: Signal<String>,
    press: impl Fn() + 'static,
) -> View {
    let name = name.to_owned();
    let active = name.clone();
    let tint = name.clone();
    let more = name == "plus";
    let selected_now = move || selected.with(|value| *value == active);
    view()
        .app_class(move || Some(SharedString::from(if more {
            "h-12 min-w-0 flex-1 items-center justify-center rounded-xl border border-border bg-muted active:bg-accent"
        } else if selected_now() {
            "h-12 min-w-0 flex-1 items-center justify-center rounded-xl bg-accent active:bg-accent"
        } else {
            "h-12 min-w-0 flex-1 items-center justify-center rounded-xl bg-card active:bg-accent"
        })))
        .role(AccessibilityRole::Button)
        .label(label.to_owned())
        .test_id(if more { "collections-more-icons" } else { &name })
        .on_press(press)
        .child(icon(json!(name), "h-5 w-5")
            .prop("tint", move || json!(if more || selected.with(|value| *value == tint) { "blue" } else { "label" })))
}

fn collection_editor(model: CollectionsScreen, key: u64, item: Value) -> View {
    let id = string(&item, "id");
    let existing = !id.is_empty();
    let name = signal(string(&item, "name"));
    let initial_icon = item["icon"].as_str().unwrap_or("folder");
    let selected = signal(initial_icon.to_owned());
    let field = signal(if initial_icon.is_ascii() {
        String::new()
    } else {
        initial_icon.to_owned()
    });
    let save = model.clone();
    let remove = model.clone();
    let delete_id = id.clone();
    let busy = model.busy;
    let rows = PRESETS.into_iter().map(|row| {
        let model = model.clone();
        view()
            .classes("flex-row gap-2")
            .children(row.into_iter().map(move |(name, label)| {
                let model = model.clone();
                symbols_button(name, tr(label), selected, move || {
                    if name == "plus" {
                        model.push(Route::Symbols(selected, field));
                    } else {
                        selected.set(name.to_owned());
                        field.set(String::new());
                    }
                })
            }))
    });
    view().classes("flex-1 bg-background")
        .child(header(if existing { tr("编辑集合") } else { tr("新建集合") }, Some(back_button(&model)), None, None))
        .child(scroll().classes("flex-1").keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .keyboard_taps(KeyboardTaps::Handled)
            .child(view().classes("gap-3 px-5 pb-24")
                .child(text(tr("名称")).classes("font-semibold text-foreground"))
                .child(input_field(tr("名称"), tr("例如工作或旅行"), name, false))
                .child(text(tr("图标")).classes("font-semibold text-foreground"))
                .children(rows)
                .child(view().classes("min-h-12 flex-row items-center rounded-xl bg-card")
                    .child(nsh_core::element::input().classes("min-h-12 min-w-0 flex-1 px-4 text-base text-foreground")
                        .label(tr("自定义图标")).placeholder(tr("输入 SF Symbols 名称或 emoji")).value(field)
                        .auto_capitalize(AutoCapitalize::None).auto_correct(false)
                        .on_change(move |value: &str| {
                            field.set(value.to_owned());
                            selected.set(value.to_owned());
                        }))
                    .child(when(move || selected.with(|value| !value.is_empty() && !PRESETS.iter().flatten().any(|(id, _)| *id == value)),
                        move || icon(move || json!(selected.get()), "mr-4 h-5 w-5"))))
                .child(action_button(tr("保存"), Tone::Primary, move || busy.get() || name.with(|name| name.trim().is_empty()),
                    "save-collection", move || {
                        let icon = selected.get_untracked();
                        save.save("collections.save", json!({"id": id, "name": name.get_untracked().trim(),
                            "icon": if icon.trim().is_empty() { "folder" } else { icon.trim() }}),
                            key, if existing { tr("集合已更新。") } else { tr("集合已创建。") });
                    }))
                .child(existing.then(|| action_button(tr("删除集合"), Tone::Danger, busy, "delete-collection",
                    move || remove.delete(delete_id.clone(), true, key))))))
}

fn snippet_editor(model: CollectionsScreen, key: u64, item: Value) -> View {
    let id = string(&item, "id");
    let existing = !id.is_empty();
    let image = item["kind"] == "image";
    let title = signal(string(&item, "title"));
    let body = signal(string(&item, "text"));
    let collection = signal(string(&item, "collectionId"));
    let collections = model.rows;
    let busy = model.busy;
    let save = model.clone();
    let remove = model.clone();
    let delete_id = id.clone();
    let image_view = image.then(|| {
        clip_image(
            &id,
            true,
            false,
            "h-60 w-full overflow-hidden rounded-2xl bg-muted",
        )
    });
    view().classes("flex-1 bg-background")
        .child(header(if !existing { tr("添加常用文本") } else if image { tr("编辑图片") } else { tr("编辑文本") },
            Some(back_button(&model)), None, None))
        .child(scroll().classes("flex-1").keyboard_dismiss_mode(KeyboardDismissMode::OnDrag).keyboard_taps(KeyboardTaps::Handled)
            .child(view().classes("gap-3 px-5 pb-24")
                .child(text(tr("标题（可选）")).classes("font-semibold text-foreground"))
                .child(input_field(tr("标题"), tr("例如配送地址"), title, false))
                .child(image_view)
                .child((!image).then(|| view().classes("gap-3")
                    .child(text(tr("正文")).classes("font-semibold text-foreground"))
                    .child(input_field(tr("正文"), tr("输入要粘贴的常用文本"), body, true))))
                .child(text(tr("集合")).classes("font-semibold text-foreground"))
                .child(view().classes("min-h-12 rounded-xl bg-card px-4").child(
                    menu("chevron.up.chevron.down", tr("集合"), "snippet-collections", move || {
                        let selected = collection.get();
                        json!(std::iter::once(json!({"id":"", "label":tr("未分组"), "selected": selected.is_empty()}))
                            .chain(collections.with(|items| items.iter().map(|item| json!({
                                "id": item["id"], "label": item["name"], "icon": item["icon"], "selected": item["id"].as_str() == Some(&selected)
                            })).collect::<Vec<_>>())).collect::<Vec<_>>())
                    }, move |id| collection.set(id.to_owned()))
                    .classes("h-12 w-full")
                    .prop("title", move || json!(collections.with(|items|
                        items.iter().find(|item| item["id"].as_str() == Some(&collection.get())).map_or_else(|| tr("未分组").to_owned(), |item| string(item, "name"))
                    )))
                    .prop("disabled", move || json!(busy.get() || collections.with(Vec::is_empty)))
                ))
                .child(action_button(tr("保存"), Tone::Primary, move || busy.get() || (!image && body.with(|text| text.trim().is_empty())),
                    "save-snippet", move || save.save("snippets.save", json!({"id": id, "title": title.get_untracked().trim(),
                        "text": body.get_untracked(), "collectionId": collection.get_untracked()}), key, tr("内容已保存。"))))
                .child(existing.then(|| action_button(tr("删除"), Tone::Danger, busy, "delete-snippet",
                    move || remove.delete(delete_id.clone(), false, key))))))
}

#[derive(Clone, PartialEq)]
enum SymbolRow {
    Heading(&'static str),
    Icons(&'static str, Vec<(String, String)>),
}

impl SymbolRow {
    fn key(&self) -> String {
        match self {
            Self::Heading(title) => (*title).to_owned(),
            Self::Icons(title, items) => format!("{title}-{}", items[0].0),
        }
    }
}

fn symbols(model: CollectionsScreen, selected: Signal<String>, field: Signal<String>) -> View {
    let query = signal(String::new());
    let names = signal(Vec::<String>::new());
    let load = model.ctx.clone();
    spawn(async move {
        if let Some(value) = load.get("collections.symbols", json!({})).await {
            names.set(
                list(&value, "names")
                    .into_iter()
                    .filter_map(|value| value.as_str().map(ToOwned::to_owned))
                    .collect(),
            );
        }
    });
    let options = computed(move || {
        let query = query.get().trim().to_lowercase();
        let mut browser = Vec::new();
        let presets = PRESETS
            .into_iter()
            .flatten()
            .filter(|(name, _)| *name != "plus")
            .collect::<Vec<_>>();
        let mut known = std::collections::HashSet::new();
        for (title, items) in std::iter::once((tr("常用"), presets.as_slice()))
            .chain(super::symbol_groups::GROUPS.iter().copied())
        {
            let title = tr(title);
            known.extend(items.iter().map(|&(name, _)| name));
            let filtered = items
                .iter()
                .filter(|(name, label)| {
                    title.to_lowercase().contains(&query) || name.contains(&query)
                        || label.contains(&query) || tr(label).to_lowercase().contains(&query)
                })
                .map(|(name, label)| ((*name).to_owned(), tr(label).to_owned()))
                .collect::<Vec<_>>();
            append_symbols(&mut browser, title, filtered);
        }
        let matches = names.with(|items| {
            items
                .iter()
                .filter(|name| !known.contains(name.as_str()) && name.contains(&query))
                .map(|name| (name.clone(), name.clone()))
                .collect::<Vec<_>>()
        });
        append_symbols(&mut browser, tr("所有系统图标"), matches);
        browser
    });
    let browser = model.clone();
    view()
        .classes("flex-1 bg-background")
        .child(header(
            tr("选取图标"),
            Some(back_button(&model)),
            None,
            Some(search(tr("搜索图标"), "collection-icon-search", query)),
        ))
        .child(
            virtual_list(
                move || options.with(Vec::len),
                move |position| {
                    let browser = browser.clone();
                    dynamic(move || {
                        let row = options.with(|items| items.get(position.index()).cloned());
                        match row {
                            Some(SymbolRow::Heading(title)) => view().child(
                                text(title)
                                    .role(AccessibilityRole::Header)
                                    .classes("mx-5 pb-2 pt-4 font-semibold text-foreground"),
                            ),
                            Some(SymbolRow::Icons(_, items)) => {
                                let remaining = 5 - items.len();
                                view()
                                    .classes("mx-5 mb-2 flex-row gap-2")
                                    .children(items.into_iter().map(|(name, label)| {
                                        let browser = browser.clone();
                                        let choice = name.clone();
                                        symbols_button(&name, &label, selected, move || {
                                            selected.set(choice.clone());
                                            field.set(String::new());
                                            browser.pop();
                                        })
                                    }))
                                    .children((0..remaining).map(|_| view().classes("flex-1")))
                            }
                            None => view(),
                        }
                    })
                },
            )
            .keys(move || {
                options.with(|items| items.iter().map(SymbolRow::key).collect::<Vec<_>>())
            })
            .estimated_item_size(px(56.0))
            .classes("flex-1")
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .keyboard_taps(KeyboardTaps::Handled)
            .content_padding_bottom(px(96.0))
            .empty(text(tr("没有匹配的图标")).classes("px-5 py-10 text-center text-muted-foreground")),
        )
}

fn append_symbols(rows: &mut Vec<SymbolRow>, title: &'static str, matches: Vec<(String, String)>) {
    if !matches.is_empty() {
        rows.push(SymbolRow::Heading(title));
        rows.extend(
            matches
                .chunks(5)
                .map(|items| SymbolRow::Icons(title, items.to_vec())),
        );
    }
}
