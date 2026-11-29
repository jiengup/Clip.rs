use super::*;
use nsh_base::{alert_dialog, nav_page, nav_stack};
use std::rc::Rc;

const FILTERS: [&str; 3] = ["all", "text", "image"];

#[derive(Clone, PartialEq)]
enum Route {
    Detail(Value),
    Edit(Value),
}

#[derive(Clone)]
pub struct HistoryScreen {
    ctx: AppContext,
    visible: Signal<bool>,
    filter: Signal<usize>,
    query: Signal<String>,
    rows: Signal<Vec<Value>>,
    cursor: Signal<Option<String>>,
    loading: Signal<bool>,
    failed: Signal<bool>,
    request: Signal<u64>,
    selection_request: Signal<u64>,
    routes: Signal<Vec<Route>>,
    busy: Signal<bool>,
}

impl HistoryScreen {
    pub fn new(ctx: AppContext, visible: Signal<bool>) -> Self {
        Self {
            ctx,
            visible,
            filter: signal(0),
            query: signal(String::new()),
            rows: signal(Vec::new()),
            cursor: signal(None),
            loading: signal(true),
            failed: signal(false),
            request: signal(0),
            selection_request: signal(0),
            routes: signal(Vec::new()),
            busy: signal(false),
        }
    }

    fn load(&self, more: bool, delay: bool) {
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
        let request = self.request.get_untracked() + 1;
        self.request.set(request);
        self.loading.set(true);
        self.failed.set(false);
        let filter = FILTERS[self.filter.get_untracked()];
        let query = self.query.get_untracked();
        let model = self.clone();
        spawn(async move {
            if delay && !query.is_empty() {
                timer(Duration::from_millis(150)).await;
                if model.request.get_untracked() != request {
                    return;
                }
            }
            let next = model
                .ctx
                .service
                .request(
                    "history.list",
                    json!({
                        "filter": filter, "query": query, "beforeID": before, "limit": 30,
                    }),
                )
                .await;
            if model.request.get_untracked() != request {
                return;
            }
            batch(|| {
                match next {
                    Ok(value) => {
                        let rows = list(&value, "items");
                        if more {
                            model.rows.update(|existing| existing.extend(rows));
                        } else {
                            model.rows.set(rows);
                        }
                        model
                            .cursor
                            .set(value["nextBeforeID"].as_str().map(ToOwned::to_owned));
                    }
                    Err(error) => {
                        model.failed.set(true);
                        model.ctx.show(error.to_string(), true);
                    }
                }
                model.loading.set(false);
            });
        });
    }

    fn pop(&self) {
        self.selection_request.update(|request| *request += 1);
        batch(|| {
            self.routes.update(|pages| {
                pages.pop();
            });
            self.visible.set(!self.routes.get_untracked().is_empty());
        });
    }

    fn push(&self, page: Route) {
        batch(|| {
            self.routes.update(|routes| routes.push(page));
            self.visible.set(true);
        });
    }

    fn action(&self, event: &str, id: &str) {
        let id = id.to_owned();
        let model = self.clone();
        match event {
            "open" | "edit" => {
                let editing = event == "edit";
                let request = model.selection_request.get_untracked() + 1;
                model.selection_request.set(request);
                spawn(async move {
                    let item = model.ctx.get("history.detail", json!({"id": id})).await;
                    if let Some(item) = item
                        && model.selection_request.get_untracked() == request
                    {
                        model.push(if editing {
                            Route::Edit(item)
                        } else {
                            Route::Detail(item)
                        });
                    }
                });
            }
            "add" => self.add(id),
            "delete" => self.remove(id),
            _ => {}
        }
    }

    fn add(&self, id: String) {
        let ctx = self.ctx.clone();
        spawn(async move {
            let Some(payload) = ctx.get("collections.list", json!({})).await else {
                return;
            };
            let collections = list(&payload, "items");
            if collections.is_empty() {
                ctx.info(tr("请先在「集合」中新建一个集合。"));
                return;
            }
            let mut sheet = alert_dialog().title(tr("添加到集合")).action_sheet();
            for collection in &collections {
                sheet = sheet.action(string(collection, "id"), string(collection, "name"));
            }
            let Ok(answer) = sheet.cancel("cancel", tr("取消")).show().await else {
                return;
            };
            let Some(target) = answer.action else {
                return;
            };
            if let Some(collection) = collections
                .iter()
                .find(|item| item["id"].as_str() == Some(target.as_ref()))
                && ctx
                    .get(
                        "history.addToCollection",
                        json!({"id": id, "collectionId": target.as_ref()}),
                    )
                    .await
                    .is_some()
            {
                let name = string(collection, "name");
                ctx.info(if i18n::is_english() { format!("Added to {name}.") } else { format!("已添加到「{name}」。") });
            }
        });
    }

    fn remove(&self, id: String) {
        let model = self.clone();
        spawn(async move {
            if cancel_delete(tr("删除这条历史？"), tr("这条记录将从历史中移除。")).await
                && model
                    .ctx
                    .get("history.delete", json!({"id": id}))
                    .await
                    .is_some()
            {
                batch(|| {
                    model.routes.set(Vec::new());
                    model.visible.set(false);
                });
                model.ctx.info(tr("历史记录已删除。"));
            }
        });
    }
}

pub fn build(model: HistoryScreen) -> impl IntoElement {
    let refresh = model.clone();
    effect(move || {
        refresh.filter.get();
        refresh.query.get();
        refresh.ctx.version.get();
        refresh.load(false, true);
    });
    let root = model.clone();
    let routes = model.routes;
    nav_stack()
        .classes("flex-1")
        .test_id("history-navigation")
        .child(
            nav_page()
                .key("history")
                .header_visible(false)
                .child(history_list(root)),
        )
        .child(each(
            move || routes.get().into_iter().enumerate().collect::<Vec<_>>(),
            |(index, _)| *index,
            move |route, index| {
                let back = model.clone();
                let content = model.clone();
                nav_page()
                    .key(format!("history-{}", index.get()))
                    .header_visible(false)
                    .on_dismiss(move || {
                        if back.routes.with_untracked(|routes| routes.len()) > index.get_untracked()
                        {
                            back.pop();
                        }
                    })
                    .child(dynamic(move || detail(content.clone(), route.get().1)))
            },
        ))
}

fn history_list(model: HistoryScreen) -> View {
    let filter = model.filter;
    let query = model.query;
    let rows = model.rows;
    let failed = model.failed;
    let loading = model.loading;
    let cursor = model.cursor;
    let retry = model.clone();
    let table = model.clone();
    view()
        .classes("flex-1 bg-background")
        .child(
            view()
                .classes("gap-3 px-5 pb-2 pt-3")
                .child(
                    view()
                        .classes("min-h-12 flex-row items-center justify-between gap-3")
                        .child(large_title(tr("历史")))
                        .child(native("ClipboardPasteButton").classes("h-12 w-12 shrink-0")),
                )
                .child(search(tr("搜索历史"), "history-search", query))
                .child(
                    native("NativeSegments")
                        .classes("h-9 w-full")
                        .prop("labels", json!([tr("全部"), tr("文本"), tr("图片")]))
                        .prop("index", move || json!(filter.get()))
                        .on_native_event(move |event: &NativeEvent| {
                            if let Some(index) = event.data["index"].as_u64() {
                                filter.set(index as usize);
                            }
                        }),
                ),
        )
        .child(
            when(
                move || !rows.with(|items| items.is_empty()),
                move || {
                    let model = table.clone();
                    native("NativeHistoryList")
                        .classes("flex-1")
                        .test_id("history-list")
                        .prop("items", move || json!(rows.get()))
                        .prop("loading", move || json!(loading.get()))
                        .prop("hasMore", move || json!(cursor.get().is_some()))
                        .on_native_event(move |event: &NativeEvent| match event.name.as_ref() {
                            "refresh" => model.load(false, false),
                            "more" => model.load(true, false),
                            "action" => model
                                .action(&string(&event.data, "action"), &string(&event.data, "id")),
                            _ => {}
                        })
                },
            )
            .otherwise(move || {
                let retry = retry.clone();
                dynamic(move || {
                    let searching = !query.get().is_empty() || filter.get() != 0;
                    let busy = loading.get();
                    let error = failed.get();
                    let reload = retry.clone();
                    empty_state(
                        if searching {
                            "magnifyingglass"
                        } else {
                            "list.clipboard"
                        },
                        if error {
                            tr("无法读取历史")
                        } else if busy {
                            tr("正在读取历史")
                        } else if searching {
                            tr("没有匹配的条目")
                        } else {
                            tr("剪贴板历史为空")
                        },
                        (!searching && !busy && !error)
                            .then_some(tr("复制文字或图片，然后点右上角的剪贴板。")),
                    )
                    .child(error.then(|| {
                        action_button(tr("重试"), Tone::Normal, false, "retry-history", move || {
                            reload.load(false, false)
                        })
                    }))
                })
            }),
        )
}

fn detail(model: HistoryScreen, route: Route) -> View {
    let (item, editing) = match route {
        Route::Detail(item) => (item, false),
        Route::Edit(item) => (item, true),
    };
    let is_image = item["kind"] == "image";
    let id = string(&item, "id");
    let title = string(&item, "title");
    let body = string(&item, "text");
    let page_title = if editing {
        tr("编辑历史").into()
    } else if !title.is_empty() {
        title.clone()
    } else if is_image {
        tr("图片").into()
    } else {
        tr("文本").into()
    };
    let back = model.clone();
    let time = item["savedAt"].as_i64().unwrap_or_default();
    let stamp = super::settings::date_label(time);
    let metadata = view()
        .classes("flex-row flex-wrap items-center justify-between gap-2")
        .child(text(if i18n::is_english() { format!("Saved {stamp}") } else { format!("保存于 {stamp}") }).classes("text-sm text-muted-foreground"))
        .child(
            item["width"]
                .as_u64()
                .zip(item["height"].as_u64())
                .map(|(w, h)| text(format!("{w} × {h}")).classes("text-sm text-muted-foreground")),
        );
    let mut content = view()
        .classes("gap-4 px-5 pb-8 pt-2")
        .child(metadata)
        .child(is_image.then(|| {
            clip_image(
                &id,
                false,
                false,
                "h-[280px] w-full overflow-hidden rounded-2xl bg-muted",
            )
        }));
    let busy = model.busy;
    if editing {
        let title = signal(title);
        let body = signal(body);
        let model = model.clone();
        content = content
            .child(text(tr("标题")).classes("text-sm font-medium text-foreground"))
            .child(input_field(tr("历史标题"), tr("可选"), title, false))
            .child((!is_image).then(|| {
                view()
                    .classes("gap-2")
                    .child(text(tr("正文")).classes("text-sm font-medium text-foreground"))
                    .child(input_field(tr("历史正文"), "", body, true))
            }))
            .child(action_button(
                tr("保存修改"),
                Tone::Primary,
                move || busy.get() || (!is_image && body.with(|s| s.trim().is_empty())),
                "save-history-edit",
                move || {
                    let model = model.clone();
                    let id = id.clone();
                    if busy.get_untracked() {
                        return;
                    }
                    busy.set(true);
                    let title = title.get_untracked().trim().to_owned();
                    let body = (!is_image).then(|| body.get_untracked());
                    let selection = model.selection_request.get_untracked();
                    let owner = model.ctx.owner;
                    owner.run(|| {
                        spawn(async move {
                            if model
                                .ctx
                                .get(
                                    "history.edit",
                                    json!({"id": id, "title": title, "text": body}),
                                )
                                .await
                                .is_some()
                            {
                                if model.selection_request.get_untracked() == selection {
                                    model.pop();
                                }
                                model.routes.update(|pages| {
                                    if let Some(Route::Detail(item)) = pages.last_mut()
                                        && item["id"] == id
                                    {
                                        item["title"] = json!(title);
                                        if let Some(body) = body {
                                            item["text"] = json!(body);
                                        }
                                    }
                                });
                                model.ctx.info(tr("修改已保存。"));
                            }
                            busy.set(false);
                        })
                    });
                },
            ));
    } else {
        let edit = model.clone();
        let add = model.clone();
        let remove = model.clone();
        let add_id = id.clone();
        let delete_id = id.clone();
        content = content
            .child((!is_image).then(|| {
                view().classes("rounded-2xl bg-card p-4").child(
                    native("NativeSelectableText")
                        .classes("w-full")
                        .prop("body", json!(body)),
                )
            }))
            .child(
                view()
                    .classes("flex-row flex-wrap gap-2")
                    .child(copy_button(&model.ctx, &id, is_image, false))
                    .child(is_image.then(|| copy_button(&model.ctx, &id, true, true)))
                    .child(action_button(
                        tr("编辑"),
                        Tone::Normal,
                        busy,
                        "edit-item",
                        move || edit.push(Route::Edit(item.clone())),
                    ))
                    .child(action_button(
                        tr("添加到集合"),
                        Tone::Normal,
                        busy,
                        "add-item",
                        move || add.add(add_id.clone()),
                    ))
                    .child(action_button(
                        tr("删除"),
                        Tone::Danger,
                        busy,
                        "delete-item",
                        move || remove.remove(delete_id.clone()),
                    )),
            );
    }
    view()
        .classes("flex-1 bg-background")
        .child(back_header(page_title, false, move || back.pop()))
        .child(
            scroll()
                .classes("flex-1")
                .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
                .child(content),
        )
}

fn copy_button(ctx: &AppContext, id: &str, image: bool, png: bool) -> View {
    let ctx = ctx.clone();
    let id: Rc<str> = id.into();
    action_button(
        if png {
            tr("复制为 PNG")
        } else if image {
            tr("复制图片")
        } else {
            tr("复制")
        },
        if png { Tone::Normal } else { Tone::Primary },
        false,
        if png { "copy-png" } else { "copy-item" },
        move || {
            let ctx = ctx.clone();
            let id = id.clone();
            spawn(async move {
                if ctx
                    .get(
                        "history.copy",
                        json!({"id": id.as_ref(), "format": if png { "png" } else { "original" }}),
                    )
                    .await
                    .is_some()
                {
                    ctx.info(if image {
                        tr("图片已复制，在目标 App 中选择粘贴。")
                    } else {
                        tr("已复制。")
                    });
                }
            });
        },
    )
}
