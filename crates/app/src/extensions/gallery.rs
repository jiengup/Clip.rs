use super::keyboard::Source;
use crate::i18n::{self, tr};
use crate::{
    native::{load_bitmap, main_thread, pin, symbol},
    store::{Kind, Result, Store},
};
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::{NSIndexPath, NSString};
use objc2_ui_kit::*;
use std::{
    cell::{Cell, RefCell},
    time::{SystemTime, UNIX_EPOCH},
};

const CARD: &str = "ClipHistoryCard";
pub const HEIGHT: f64 = 148.0;
#[derive(Clone)]
pub struct Row {
    pub id: i64,
    pub kind: Kind,
    pub snippet: bool,
    title: String,
    body: String,
    saved_at: Option<i64>,
}

struct Pages {
    store: Store,
    source: Source,
    rows: Vec<Row>,
    before: Option<i64>,
}
impl Pages {
    fn take_page(&mut self) -> Result<()> {
        match self.source {
            Source::History(kind) => {
                let page = self.store.history(kind, "", self.before)?;
                self.before = page.next_cursor;
                self.rows.extend(page.items.into_iter().map(|clip| Row {
                    id: clip.id,
                    kind: clip.kind,
                    title: String::new(),
                    body: clip.preview,
                    saved_at: Some(clip.saved_at),
                    snippet: false,
                }));
            }
            Source::Collection(collection) => {
                let page = self.store.snippets(collection, "", self.before)?;
                self.before = page.next_cursor;
                self.rows.extend(page.items.into_iter().map(|item| Row {
                    id: item.id,
                    kind: item.kind,
                    title: item.title,
                    body: item.preview,
                    saved_at: None,
                    snippet: true,
                }));
            }
        }
        Ok(())
    }
}

struct GalleryState {
    pages: RefCell<Pages>,
    select: Box<dyn Fn(Row)>,
    loading: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ClipHistoryGalleryDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = GalleryState]
    struct GalleryDelegate;
    unsafe impl NSObjectProtocol for GalleryDelegate {}
    unsafe impl UIScrollViewDelegate for GalleryDelegate {}
    unsafe impl UICollectionViewDelegate for GalleryDelegate {
        #[unsafe(method(collectionView:didSelectItemAtIndexPath:))]
        fn selected(&self, view: &UICollectionView, path: &NSIndexPath) {
            view.deselectItemAtIndexPath_animated(path, true);
            let row = self
                .ivars()
                .pages
                .borrow()
                .rows
                .get(path.item() as usize)
                .cloned();
            if let Some(row) = row {
                (self.ivars().select)(row);
            }
        }

        #[unsafe(method(collectionView:willDisplayCell:forItemAtIndexPath:))]
        fn display(&self, view: &UICollectionView, _: &UICollectionViewCell, path: &NSIndexPath) {
            let pages = self.ivars().pages.borrow();
            if pages.before.is_none()
                || path.item() as usize + 5 < pages.rows.len()
                || self.ivars().loading.replace(true)
            {
                return;
            }
            drop(pages);
            let weak_self = objc2::rc::Weak::new(self);
            let weak_view = objc2::rc::Weak::new(view);
            let mtm = self.mtm();
            let pending = dispatch2::MainThreadBound::new((weak_self, weak_view), mtm);
            dispatch2::DispatchQueue::main().exec_async(move || {
                let (delegate, view) = pending.get(main_thread());
                if let (Some(delegate), Some(view)) = (delegate.load(), view.load()) {
                    let changed = {
                        let mut pages = delegate.ivars().pages.borrow_mut();
                        let start = pages.rows.len();
                        pages.take_page().is_ok() && pages.rows.len() != start
                    };
                    if changed {
                        view.reloadData();
                    }
                    delegate.ivars().loading.set(false);
                }
            });
        }
    }
    unsafe impl UICollectionViewDelegateFlowLayout for GalleryDelegate {
        #[unsafe(method(collectionView:layout:sizeForItemAtIndexPath:))]
        fn size(
            &self,
            collection: &UICollectionView,
            _: &UICollectionViewLayout,
            _: &NSIndexPath,
        ) -> CGSize {
            let bounds = collection.bounds().size;
            CGSize::new((bounds.width * 0.39).clamp(112.0, 150.0), HEIGHT)
        }
    }
    unsafe impl UICollectionViewDataSource for GalleryDelegate {
        #[unsafe(method(collectionView:numberOfItemsInSection:))]
        fn count(&self, _: &UICollectionView, _: isize) -> isize {
            self.ivars().pages.borrow().rows.len() as isize
        }

        #[unsafe(method_id(collectionView:cellForItemAtIndexPath:))]
        fn cell(
            &self,
            view: &UICollectionView,
            path: &NSIndexPath,
        ) -> Retained<UICollectionViewCell> {
            let cell = view.dequeueReusableCellWithReuseIdentifier_forIndexPath(
                &NSString::from_str(CARD),
                path,
            );
            let pages = self.ivars().pages.borrow();
            if let Some(row) = pages.rows.get(path.item() as usize) {
                configure_cell(&cell, row, &pages.store);
            }
            cell
        }
    }
);

pub struct Gallery {
    pub view: Retained<UICollectionView>,
    _delegate: Retained<GalleryDelegate>,
}

impl Gallery {
    pub fn new(store: Store, source: Source, select: impl Fn(Row) + 'static) -> Result<Self> {
        let mtm = main_thread();
        let mut pages = Pages {
            store,
            source,
            rows: Vec::new(),
            before: None,
        };
        pages.take_page()?;
        let empty = pages.rows.is_empty();
        let delegate = GalleryDelegate::alloc(mtm).set_ivars(GalleryState {
            pages: RefCell::new(pages),
            select: Box::new(select),
            loading: Cell::new(false),
        });
        let delegate: Retained<GalleryDelegate> = unsafe { msg_send![super(delegate), init] };
        let layout = UICollectionViewFlowLayout::new(mtm);
        layout.setScrollDirection(UICollectionViewScrollDirection::Horizontal);
        layout.setMinimumLineSpacing(9.0);
        let view = UICollectionView::initWithFrame_collectionViewLayout(
            UICollectionView::alloc(mtm),
            CGRect::ZERO,
            &layout,
        );
        view.setBackgroundColor(Some(&UIColor::clearColor()));
        view.setAlwaysBounceHorizontal(true);
        view.setClipsToBounds(true);
        view.setContentInsetAdjustmentBehavior(UIScrollViewContentInsetAdjustmentBehavior::Never);
        view.setShowsHorizontalScrollIndicator(false);
        super::super::native::label(&view, Some(tr("剪贴板卡片")));
        unsafe {
            view.registerClass_forCellWithReuseIdentifier(
                Some(UICollectionViewCell::class()),
                &NSString::from_str(CARD),
            );
            view.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        view.setDataSource(Some(ProtocolObject::from_ref(&*delegate)));
        if empty {
            let message = match source {
                Source::History(_) => tr("还没有可显示的历史"),
                Source::Collection(None) => tr("在 Clip.rs 主 App 添加常用文字"),
                Source::Collection(Some(_)) => tr("这个集合还没有内容"),
            };
            let empty = text(message, unsafe { UIFontTextStyleSubheadline }, 2);
            empty.setTextAlignment(NSTextAlignment::Center);
            unsafe {
                empty.setTextColor(Some(&UIColor::secondaryLabelColor()));
            }
            view.setBackgroundView(Some(&empty));
        }
        Ok(Self {
            view,
            _delegate: delegate,
        })
    }
}

fn configure_cell(cell: &UICollectionViewCell, row: &Row, store: &Store) {
    let mtm = main_thread();
    let content = cell.contentView();
    for subview in content.subviews().iter() {
        subview.removeFromSuperview();
    }
    content.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
    content.layer().setCornerRadius(12.0);
    content.setClipsToBounds(true);

    let details = UIStackView::initWithFrame(UIStackView::alloc(mtm), CGRect::ZERO);
    details.setAxis(UILayoutConstraintAxis::Vertical);
    details.setSpacing(5.0);
    pin(&content, &details, 9.0);
    if !row.title.is_empty() {
        let heading = text(&row.title, unsafe { UIFontTextStyleCaption1 }, 1);
        unsafe {
            heading.setTextColor(Some(&UIColor::secondaryLabelColor()));
        }
        details.addArrangedSubview(&heading);
    }
    if row.kind == Kind::Image {
        let image = UIImageView::initWithFrame(UIImageView::alloc(mtm), CGRect::ZERO);
        image.setContentMode(UIViewContentMode::ScaleAspectFill);
        image.setClipsToBounds(true);
        image.layer().setCornerRadius(6.0);
        image.setImage(symbol("photo").as_deref());
        let thumbnail = Weak::new(&*image);
        load_bitmap(store.clone(), row.id, row.snippet, true, move |bitmap| {
            if let (Some(thumbnail), Some(bitmap)) = (thumbnail.load(), bitmap) {
                thumbnail.setImage(Some(&bitmap));
            }
        });
        image
            .heightAnchor()
            .constraintLessThanOrEqualToConstant(80.0)
            .setActive(true);
        image.setContentCompressionResistancePriority_forAxis(
            250.0,
            UILayoutConstraintAxis::Vertical,
        );
        details.addArrangedSubview(&image);
    } else {
        let preview = text(&row.body, unsafe { UIFontTextStyleSubheadline }, 4);
        preview.setContentCompressionResistancePriority_forAxis(
            250.0,
            UILayoutConstraintAxis::Vertical,
        );
        details.addArrangedSubview(&preview);
    }
    let spacer = UIView::initWithFrame(UIView::alloc(mtm), CGRect::ZERO);
    details.addArrangedSubview(&spacer);
    let time = row.saved_at.map(relative_time);
    if let Some(time) = &time {
        let time = text(time, unsafe { UIFontTextStyleCaption2 }, 1);
        time.setTextAlignment(NSTextAlignment::Right);
        unsafe {
            time.setTextColor(Some(&UIColor::secondaryLabelColor()));
            time.setFont(Some(&UIFont::monospacedDigitSystemFontOfSize_weight(
                10.0,
                UIFontWeightRegular,
            )));
        }
        details.addArrangedSubview(&time);
    }
    let label = if row.kind == Kind::Image {
        if row.title.is_empty() {
            tr("图片")
        } else {
            &row.title
        }
    } else if row.title.is_empty() {
        &row.body
    } else {
        &row.title
    };
    crate::native::label(cell, Some(label));
    let value = time.as_deref().map(NSString::from_str);
    unsafe {
        let _: () = msg_send![cell, setIsAccessibilityElement: true];
        let _: () = msg_send![cell, setAccessibilityTraits: UIAccessibilityTraitButton];
        let _: () = msg_send![cell, setAccessibilityValue: value.as_deref()];
    }
}

fn text(content: &str, style: &NSString, lines: isize) -> Retained<UILabel> {
    let label = UILabel::initWithFrame(UILabel::alloc(main_thread()), CGRect::ZERO);
    label.setText(Some(&NSString::from_str(content)));
    label.setNumberOfLines(lines);
    unsafe {
        label.setFont(Some(&UIFont::preferredFontForTextStyle(style)));
    }
    label
}

fn relative_time(saved: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let elapsed = (now - saved).max(0);
    match elapsed {
        0..60 => if i18n::is_english() { format!("{elapsed}s ago") } else { format!("{elapsed} 秒前") },
        60..3600 => if i18n::is_english() { format!("{}m ago", elapsed / 60) } else { format!("{} 分钟前", elapsed / 60) },
        3600..86400 => if i18n::is_english() { format!("{}h ago", elapsed / 3600) } else { format!("{} 小时前", elapsed / 3600) },
        86400..2592000 => if i18n::is_english() { format!("{}d ago", elapsed / 86400) } else { format!("{} 天前", elapsed / 86400) },
        2592000..31536000 => tr("不到 1 年前").into(),
        _ => if i18n::is_english() { format!("{}y ago", elapsed / 31536000) } else { format!("{} 年前", elapsed / 31536000) },
    }
}
