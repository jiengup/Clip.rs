mod controls;
mod history;

use crate::{
    clipboard,
    store::{Result, Store},
};
use nsh_platform_ios::{AppView, NativeComponent};
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSData, NSProcessInfo, NSString};
use objc2_ui_kit::*;
use serde_json::Value;
use std::{rc::Rc, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub fn register(
    app: &AppView,
    store: Store,
    on_paste: impl Fn(Result<usize>, usize) + Send + Sync + 'static,
) {
    let on_paste = Arc::new(on_paste);
    app.register_component(
        "ClipboardPasteButton",
        Rc::new(move |_| {
            let mtm = main_thread();
            let paste = clipboard::PasteControl::new(mtm, "app", on_paste.clone()).into_view();
            if modern_glass() {
                let effect = UIGlassEffect::effectWithStyle(UIGlassEffectStyle::Regular, mtm);
                effect.setInteractive(true);
                let glass = UIVisualEffectView::initWithEffect(
                    UIVisualEffectView::alloc(mtm),
                    Some(&effect),
                );
                glass.setCornerConfiguration(&UICornerConfiguration::capsuleConfiguration());
                pin(&glass.contentView(), &paste, 2.0);
                Box::new(PasteView(glass.into_super()))
            } else {
                Box::new(PasteView(paste.into_super().into_super()))
            }
        }),
    );
    app.register_component("CollectionIcon", Rc::new(|_| Box::new(Icon::new())));
    let images = store.clone();
    app.register_component(
        "ClipboardImage",
        Rc::new(move |_| Box::new(ClipImage::new(images.clone()))),
    );
    app.register_component(
        "NativeHistoryList",
        Rc::new(move |context| Box::new(history::HistoryList::new(context, store.clone()))),
    );
    controls::register(app);
}

struct PasteView(Retained<UIView>);
impl NativeComponent for PasteView {
    fn view(&self) -> &UIView {
        &self.0
    }
    fn set_prop(&mut self, _: &str, _: Option<&Value>) {}
}

pub(crate) fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("Native Shell mounts iOS controls on the main thread")
}

pub(crate) fn modern_glass() -> bool {
    NSProcessInfo::processInfo()
        .operatingSystemVersion()
        .majorVersion
        >= 26
}

pub(crate) fn pin(parent: &UIView, child: &UIView, padding: f64) {
    parent.addSubview(child);
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    NSLayoutConstraint::activateConstraints(
        &NSArray::from_retained_slice(&[
            child
                .topAnchor()
                .constraintEqualToAnchor_constant(&parent.topAnchor(), padding),
            child
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&parent.bottomAnchor(), -padding),
            child
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&parent.leadingAnchor(), padding),
            child
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&parent.trailingAnchor(), -padding),
        ]),
        main_thread(),
    );
}

pub(crate) fn symbol(name: &str) -> Option<Retained<UIImage>> {
    UIImage::systemImageNamed(&NSString::from_str(
        name.strip_prefix("symbol:").unwrap_or(name),
    ))
}

pub fn valid_icon(icon: &str) -> bool {
    let name = icon.to_owned();
    clipboard::on_main(move || symbol(&name).is_some())
        || (icon.graphemes(true).count() == 1
            && icon
                .chars()
                .any(|c| matches!(c as u32, 0x1F000..=0x1FAFF | 0xFE0F | 0x20E3)))
}

pub(crate) fn action(
    title: &str,
    image: Option<&UIImage>,
    perform: impl Fn(&UIAction) + 'static,
) -> Retained<UIAction> {
    let handler = block2::RcBlock::new(move |action: std::ptr::NonNull<UIAction>| {
        // UIKit keeps the sender alive and delivers a UIAction on its main queue.
        perform(unsafe { action.as_ref() });
    });
    // UIKit copies the block and calls it on the main thread.
    unsafe {
        UIAction::actionWithTitle_image_identifier_handler(
            &NSString::from_str(title),
            image,
            None,
            std::ptr::from_ref(&*handler).cast_mut(),
            main_thread(),
        )
    }
}

pub(crate) fn add_action(
    control: &UIControl,
    event: UIControlEvents,
    perform: impl Fn(&UIAction) + 'static,
) {
    control.addAction_forControlEvents(&action("", None, perform), event);
}

struct Icon {
    view: Retained<UIView>,
    image: Retained<UIImageView>,
    emoji: Retained<UILabel>,
}

impl Icon {
    fn new() -> Self {
        let mtm = main_thread();
        let view = UIView::initWithFrame(UIView::alloc(mtm), CGRect::ZERO);
        let image = UIImageView::initWithFrame(UIImageView::alloc(mtm), CGRect::ZERO);
        let emoji = UILabel::initWithFrame(UILabel::alloc(mtm), CGRect::ZERO);
        image.setContentMode(UIViewContentMode::ScaleAspectFit);
        unsafe {
            image.setTintColor(Some(&UIColor::labelColor()));
        }
        emoji.setTextAlignment(NSTextAlignment::Center);
        emoji.setAdjustsFontSizeToFitWidth(true);
        pin(&view, &image, 0.0);
        pin(&view, &emoji, 0.0);
        Self { view, image, emoji }
    }
}
impl NativeComponent for Icon {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "icon" => {
                let name = value.and_then(Value::as_str).unwrap_or("folder");
                let image = symbol(name);
                self.emoji.setText(
                    image
                        .is_none()
                        .then(|| NSString::from_str(name.strip_prefix("emoji:").unwrap_or(name)))
                        .as_deref(),
                );
                self.image.setImage(image.as_deref());
            }
            "tint" => unsafe {
                self.image
                    .setTintColor(Some(&*match value.and_then(Value::as_str) {
                        Some("secondary") => UIColor::secondaryLabelColor(),
                        Some("white") => UIColor::whiteColor(),
                        Some("blue") => UIColor::systemBlueColor(),
                        _ => UIColor::labelColor(),
                    }));
            },
            _ => {}
        }
    }
}

pub(crate) fn load_bitmap(
    store: Store,
    id: i64,
    snippet: bool,
    thumbnail: bool,
    receive: impl FnOnce(Option<Retained<UIImage>>) + 'static,
) {
    use dispatch2::{DispatchQueue, DispatchRetained, MainThreadBound};
    use std::sync::OnceLock;
    static IMAGES: OnceLock<DispatchRetained<DispatchQueue>> = OnceLock::new();
    let callback = MainThreadBound::new(receive, main_thread());
    IMAGES
        .get_or_init(|| DispatchQueue::new("clip-history.previews", None))
        .exec_async(move || {
            let bytes = store
                .image(id, snippet, thumbnail)
                .ok()
                .map(|image| image.0);
            DispatchQueue::main().exec_async(move || {
                let image =
                    bytes.and_then(|bytes| UIImage::imageWithData(&NSData::with_bytes(&bytes)));
                callback.into_inner(main_thread())(image);
            });
        });
}

struct ClipImage {
    view: Retained<UIImageView>,
    store: Store,
    id: Option<i64>,
    thumbnail: bool,
    snippet: bool,
    revision: Rc<std::cell::Cell<u64>>,
}
impl ClipImage {
    fn new(store: Store) -> Self {
        let mtm = main_thread();
        let view = UIImageView::initWithFrame(UIImageView::alloc(mtm), CGRect::ZERO);
        view.setClipsToBounds(true);
        Self {
            view,
            store,
            id: None,
            thumbnail: true,
            snippet: false,
            revision: Rc::new(std::cell::Cell::new(0)),
        }
    }
}
impl NativeComponent for ClipImage {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "clipID" => self.id = value.and_then(Value::as_str).and_then(|id| id.parse().ok()),
            "thumbnail" => self.thumbnail = value.and_then(Value::as_bool).unwrap_or(true),
            "snippet" => self.snippet = value.and_then(Value::as_bool).unwrap_or(false),
            _ => return,
        }
        self.view.setContentMode(if self.thumbnail {
            UIViewContentMode::ScaleAspectFill
        } else {
            UIViewContentMode::ScaleAspectFit
        });
        let request = self.revision.get() + 1;
        self.revision.set(request);
        self.view.setImage(None);
        if let Some(id) = self.id {
            let view = objc2::rc::Weak::new(&*self.view);
            let revision = self.revision.clone();
            load_bitmap(
                self.store.clone(),
                id,
                self.snippet,
                self.thumbnail,
                move |image| {
                    if revision.get() == request
                        && let Some(view) = view.load()
                    {
                        view.setImage(image.as_deref());
                    }
                },
            );
        }
    }
}

pub(crate) fn label(view: &UIView, label: Option<&str>) {
    let label = label.map(NSString::from_str);
    // Accessibility is a UIKit protocol exposed by every UIView.
    unsafe {
        let _: () = objc2::msg_send![view, setAccessibilityLabel: label.as_deref()];
    }
}
