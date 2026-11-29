use super::{action, add_action, load_bitmap, main_thread, symbol};
use crate::i18n::{self, tr};
use crate::store::Store;
use block2::{DynBlock, RcBlock};
use nsh_platform_ios::{ComponentContext, NativeComponent};
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDate, NSDateFormatter, NSDateFormatterStyle, NSIndexPath, NSLocale, NSNumber,
    NSString,
};
use objc2_ui_kit::*;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ptr::NonNull,
    rc::Rc,
};

type Snapshot = NSDiffableDataSourceSnapshot<NSNumber, NSString>;
type DataSource = UITableViewDiffableDataSource<NSNumber, NSString>;

#[derive(PartialEq, Eq)]
struct Row {
    id: String,
    title: String,
    saved_at: i64,
    image: bool,
}
impl Row {
    fn from_value(data: &Value) -> Option<Self> {
        let image = data["kind"] == "image";
        let title = data["title"].as_str().unwrap_or_else(|| {
            if image {
                tr("图片")
            } else {
                data["preview"].as_str().unwrap_or_default()
            }
        });
        Some(Self {
            id: data["id"].as_str()?.to_owned(),
            title: title.to_owned(),
            saved_at: data["savedAt"].as_i64()?,
            image,
        })
    }
}

struct Data {
    context: ComponentContext,
    rows: RefCell<HashMap<String, Row>>,
    has_more: Cell<bool>,
    loading: Cell<bool>,
}
impl Data {
    fn emit(&self, event: &str, id: &NSString) {
        self.context
            .emit("action", json!({"id":id.to_string(), "action":event}));
    }
}

struct DelegateState {
    rows: Rc<Data>,
    source: Retained<DataSource>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ClipHistoryTableDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateState]
    struct TableDelegate;
    unsafe impl NSObjectProtocol for TableDelegate {}
    unsafe impl UIScrollViewDelegate for TableDelegate {}

    unsafe impl UITableViewDelegate for TableDelegate {
        #[unsafe(method(tableView:didSelectRowAtIndexPath:))]
        fn did_select(&self, table: &UITableView, path: &NSIndexPath) {
            table.deselectRowAtIndexPath_animated(path, true);
            if let Some(id) = self.ivars().source.itemIdentifierForIndexPath(path) {
                self.ivars().rows.emit("open", &id);
            }
        }
        #[unsafe(method(tableView:willDisplayCell:forRowAtIndexPath:))]
        fn will_display(&self, _: &UITableView, _: &UITableViewCell, path: &NSIndexPath) {
            let data = &self.ivars().rows;
            if data.has_more.get()
                && !data.loading.get()
                && path.row() as usize + 5 >= data.rows.borrow().len()
            {
                data.context.emit("more", json!({}));
            }
        }
        #[unsafe(method_id(tableView:leadingSwipeActionsConfigurationForRowAtIndexPath:))]
        fn leading(
            &self,
            _: &UITableView,
            path: &NSIndexPath,
        ) -> Option<Retained<UISwipeActionsConfiguration>> {
            (|| {
                let id = self.ivars().source.itemIdentifierForIndexPath(path)?;
                let data = &self.ivars().rows;
                let choices = [
                    swipe(
                        data,
                        &id,
                        tr("编辑"),
                        "pencil",
                        "edit",
                        &UIColor::systemBlueColor(),
                    ),
                    swipe(
                        data,
                        &id,
                        tr("添加"),
                        "folder.badge.plus",
                        "add",
                        &UIColor::systemGrayColor(),
                    ),
                ];
                Some(configuration(&choices))
            })()
        }
        #[unsafe(method_id(tableView:trailingSwipeActionsConfigurationForRowAtIndexPath:))]
        fn trailing(
            &self,
            _: &UITableView,
            path: &NSIndexPath,
        ) -> Option<Retained<UISwipeActionsConfiguration>> {
            (|| {
                let id = self.ivars().source.itemIdentifierForIndexPath(path)?;
                let remove = swipe(
                    &self.ivars().rows,
                    &id,
                    tr("删除"),
                    "trash",
                    "delete",
                    &UIColor::systemRedColor(),
                );
                Some(configuration(&[remove]))
            })()
        }
        #[unsafe(method_id(tableView:contextMenuConfigurationForRowAtIndexPath:point:))]
        fn menu(
            &self,
            _: &UITableView,
            path: &NSIndexPath,
            _: CGPoint,
        ) -> Option<Retained<UIContextMenuConfiguration>> {
            (|| {
                let id = self.ivars().source.itemIdentifierForIndexPath(path)?;
                let data = self.ivars().rows.clone();
                let options = RcBlock::new(move |_: NonNull<NSArray<UIMenuElement>>| {
                    let actions = [
                        (tr("编辑"), "pencil", "edit"),
                        (tr("添加到集合"), "folder.badge.plus", "add"),
                        (tr("删除"), "trash", "delete"),
                    ]
                    .map(|(title, icon, event)| {
                        let id = id.clone();
                        let data = data.clone();
                        let choice = action(title, symbol(icon).as_deref(), move |_| {
                            data.emit(event, &id)
                        });
                        if event == "delete" {
                            choice.setAttributes(UIMenuElementAttributes::Destructive);
                        }
                        choice.into_super()
                    });
                    Retained::autorelease_ptr(UIMenu::menuWithTitle_children(
                        &NSString::from_str(""),
                        &NSArray::from_retained_slice(&actions),
                        main_thread(),
                    ))
                });
                // UIKit retains the action provider and calls it on the main thread.
                Some(unsafe {
                    UIContextMenuConfiguration::configurationWithIdentifier_previewProvider_actionProvider(
                None, std::ptr::null_mut(), std::ptr::from_ref(&*options).cast_mut(), self.mtm(),
            )
                })
            })()
        }
    }
);

fn swipe(
    data: &Rc<Data>,
    id: &NSString,
    title: &str,
    icon: &str,
    event: &'static str,
    color: &UIColor,
) -> Retained<UIContextualAction> {
    let context = data.context.clone();
    let id = id.to_string();
    let destructive = event == "delete";
    let handler = RcBlock::new(
        move |_: NonNull<UIContextualAction>,
              _: NonNull<UIView>,
              done: NonNull<DynBlock<dyn Fn(Bool)>>| {
            // UIKit owns the completion block for this action.
            unsafe { done.as_ref() }.call((Bool::new(!destructive),));
            context.emit("action", json!({"id": id, "action": event}));
        },
    );
    let style = if destructive {
        UIContextualActionStyle::Destructive
    } else {
        UIContextualActionStyle::Normal
    };
    let action = unsafe {
        UIContextualAction::contextualActionWithStyle_title_handler(
            style,
            Some(&NSString::from_str(title)),
            std::ptr::from_ref(&*handler).cast_mut(),
            main_thread(),
        )
    };
    action.setImage(symbol(icon).as_deref());
    action.setBackgroundColor(Some(color));
    action
}

fn configuration(
    actions: &[Retained<UIContextualAction>],
) -> Retained<UISwipeActionsConfiguration> {
    let config = UISwipeActionsConfiguration::configurationWithActions(
        &NSArray::from_retained_slice(actions),
        main_thread(),
    );
    config.setPerformsFirstActionWithFullSwipe(false);
    config
}

pub struct HistoryList {
    view: Retained<UITableView>,
    refresh: Retained<UIRefreshControl>,
    delegate: Retained<TableDelegate>,
}

impl HistoryList {
    pub fn new(context: ComponentContext, store: Store) -> Self {
        let mtm = main_thread();
        let view = UITableView::initWithFrame_style(
            UITableView::alloc(mtm),
            CGRect::ZERO,
            UITableViewStyle::InsetGrouped,
        );
        let refresh = UIRefreshControl::initWithFrame(UIRefreshControl::alloc(mtm), CGRect::ZERO);
        let data = Rc::new(Data {
            context: context.clone(),
            rows: RefCell::new(HashMap::new()),
            has_more: Cell::new(false),
            loading: Cell::new(false),
        });
        let cell_id = NSString::from_str("history");
        unsafe {
            view.registerClass_forCellReuseIdentifier(Some(UITableViewCell::class()), &cell_id);
        }
        let date = NSDateFormatter::new();
        date.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(
            &NSString::from_str(if i18n::is_english() { "en_US" } else { "zh_CN" }),
        )));
        date.setDateStyle(NSDateFormatterStyle::MediumStyle);
        date.setTimeStyle(NSDateFormatterStyle::ShortStyle);

        let rows = data.clone();
        let provider = RcBlock::new(
            move |table: NonNull<UITableView>,
                  path: NonNull<NSIndexPath>,
                  item: NonNull<AnyObject>| {
                // All three objects are retained by UITableView for the duration of this provider.
                let (table, path, item) = unsafe { (table.as_ref(), path.as_ref(), item.as_ref()) };
                let cell = table.dequeueReusableCellWithIdentifier_forIndexPath(&cell_id, path);
                if let Some(item) = item.downcast_ref::<NSString>()
                    && let Some(row) = rows.rows.borrow().get(&item.to_string())
                {
                    configure_cell(&cell, row, &date, &store);
                }
                Retained::autorelease_ptr(cell)
            },
        );
        let source = unsafe {
            DataSource::initWithTableView_cellProvider(
                DataSource::alloc(mtm),
                &view,
                std::ptr::from_ref(&*provider).cast_mut(),
            )
        };
        let delegate = TableDelegate::alloc(mtm).set_ivars(DelegateState { rows: data, source });
        let delegate: Retained<TableDelegate> = unsafe { msg_send![super(delegate), init] };
        unsafe {
            view.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        view.setBackgroundColor(Some(&UIColor::clearColor()));
        view.setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
        view.setContentInset(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 92.0,
            right: 0.0,
        });
        view.setVerticalScrollIndicatorInsets(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 76.0,
            right: 0.0,
        });
        view.setKeyboardDismissMode(UIScrollViewKeyboardDismissMode::OnDrag);
        view.setRowHeight(-1.0);
        view.setEstimatedRowHeight(76.0);
        view.setSectionHeaderTopPadding(0.0);
        view.setSectionHeaderHeight(f64::MIN_POSITIVE);
        view.setSectionFooterHeight(f64::MIN_POSITIVE);
        view.setTableHeaderView(Some(&UIView::initWithFrame(
            UIView::alloc(mtm),
            CGRect {
                origin: CGPoint::ZERO,
                size: CGSize::new(1.0, 1.0),
            },
        )));
        view.setRefreshControl(Some(&refresh));
        add_action(&refresh, UIControlEvents::ValueChanged, move |_| {
            context.emit("refresh", json!({}))
        });
        Self {
            view,
            refresh,
            delegate,
        }
    }
}

impl NativeComponent for HistoryList {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        let state = self.delegate.ivars();
        match name {
            "items" => {
                let mut rows = Vec::new();
                let mut changed = Vec::new();
                let mut by_id = HashMap::new();
                for row in value
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Row::from_value)
                {
                    let id = NSString::from_str(&row.id);
                    if state
                        .rows
                        .rows
                        .borrow()
                        .get(&row.id)
                        .is_some_and(|previous| previous != &row)
                    {
                        changed.push(id.clone());
                    }
                    rows.push(id);
                    by_id.insert(row.id.clone(), row);
                }
                state.rows.rows.replace(by_id);
                let snapshot = Snapshot::new();
                snapshot.appendSectionsWithIdentifiers(&NSArray::from_retained_slice(&[
                    NSNumber::new_i32(0),
                ]));
                snapshot.appendItemsWithIdentifiers(&NSArray::from_retained_slice(&rows));
                snapshot.reconfigureItemsWithIdentifiers(&NSArray::from_retained_slice(&changed));
                state
                    .source
                    .applySnapshot_animatingDifferences(&snapshot, false);
            }
            "loading" => {
                let loading = value.and_then(Value::as_bool).unwrap_or_default();
                state.rows.loading.set(loading);
                if !loading {
                    self.refresh.endRefreshing();
                }
            }
            "hasMore" => state
                .rows
                .has_more
                .set(value.and_then(Value::as_bool).unwrap_or_default()),
            _ => {}
        }
    }
}

fn configure_cell(cell: &UITableViewCell, row: &Row, formatter: &NSDateFormatter, store: &Store) {
    let config = cell.defaultContentConfiguration();
    config.setText(Some(&NSString::from_str(&row.title)));
    config.textProperties().setNumberOfLines(2);
    config.setSecondaryText(Some(&formatter.stringFromDate(
        &NSDate::dateWithTimeIntervalSince1970(row.saved_at as f64 / 1000.0),
    )));
    config
        .secondaryTextProperties()
        .setColor(&UIColor::secondaryLabelColor());
    config.setDirectionalLayoutMargins(NSDirectionalEdgeInsets {
        top: 12.0,
        leading: 16.0,
        bottom: 12.0,
        trailing: 16.0,
    });
    cell.setAccessoryType(UITableViewCellAccessoryType::DisclosureIndicator);
    let id = row
        .id
        .parse::<i64>()
        .expect("history storage returns numeric IDs");
    cell.setTag(id as isize);
    if row.image {
        config.setImage(symbol("photo").as_deref());
        config
            .imageProperties()
            .setMaximumSize(CGSize::new(54.0, 54.0));
        config.imageProperties().setCornerRadius(9.0);
        let owner = objc2::rc::Weak::new(cell);
        let image_config = config.clone();
        load_bitmap(store.clone(), id, false, true, move |image| {
            if let (Some(cell), Some(image)) = (owner.load(), image)
                && cell.tag() == id as isize
            {
                image_config.setImage(Some(&image));
                cell.setContentConfiguration(Some(ProtocolObject::from_ref(&*image_config)));
            }
        });
    }
    cell.setContentConfiguration(Some(ProtocolObject::from_ref(&*config)));
}
