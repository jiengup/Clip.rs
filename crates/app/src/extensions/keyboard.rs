use super::gallery::{Gallery, HEIGHT, Row};
use crate::clipboard;
use crate::i18n::{self, tr};
use crate::permissions::Permission;
use crate::store::{Collection, Kind, Settings, Snippet, Store};
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    sel,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDate, NSNotification, NSNotificationCenter, NSRunLoop, NSRunLoopCommonModes,
    NSString, NSTimer,
};
use objc2_ui_kit::{
    NSLineBreakMode, NSTextAlignment, UIAction, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIButtonType, UIColor, UIControlEvents, UIFont,
    UIGraphicsImageRenderer, UIGraphicsImageRendererContext, UIImage, UIImageRenderingMode,
    UIImageSymbolConfiguration, UIInputView, UIInputViewController, UIInputViewStyle, UIKeyInput,
    UILabel, UILayoutConstraintAxis, UIMenu, UIMenuElement, UIMenuElementState, UIMenuOptions,
    UIResponder, UIStackView, UIView, UIViewController,
};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    History(Option<Kind>),
    Collection(Option<i64>),
}

struct Panel {
    source: Cell<Source>,
    visible: Cell<bool>,
    revision: Cell<Option<isize>>,
    gallery: RefCell<Option<Gallery>>,
    status: RefCell<Option<Retained<UILabel>>>,
    new_items: RefCell<Option<Retained<UIButton>>>,
    delete_timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    #[unsafe(super(UIInputView, UIView, UIResponder, NSObject))]
    #[name = "ClipHistoryKeyboardPanel"]
    #[thread_kind = MainThreadOnly]
    #[ivars = Panel]
    struct KeyboardPanel;
);

define_class!(
    #[unsafe(super(UIInputViewController, UIViewController, objc2_ui_kit::UIResponder, NSObject))]
    #[name = "ClipHistoryRustKeyboard"]
    #[thread_kind = MainThreadOnly]
    struct Keyboard;

    impl Keyboard {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            i18n::refresh();
            let view = KeyboardPanel::alloc(self.mtm()).set_ivars(Panel {
                source: Cell::new(Source::History(None)), visible: Cell::new(false), revision: Cell::new(None),
                gallery: RefCell::new(None), status: RefCell::new(None), new_items: RefCell::new(None),
                delete_timer: RefCell::new(None),
            });
            let view: Retained<KeyboardPanel> = unsafe { msg_send![super(view), initWithFrame: CGRect::ZERO, inputViewStyle: UIInputViewStyle::Keyboard] };
            view.setAllowsSelfSizing(true);
            self.setInputView(Some(&view));
            self.setPreferredContentSize(CGSize::new(0.0, 260.0));
        }

        #[unsafe(method(viewDidLoad))]
        fn did_load(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLoad] };
            if let Some(view) = self.view() {
                let height = view.heightAnchor().constraintEqualToConstant(260.0);
                height.setPriority(750.0);
                height.setActive(true);
            }
            // UIKit publishes this notification whenever the general pasteboard changes.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    self, sel!(pasteboardChanged:), Some(objc2_ui_kit::UIPasteboardChangedNotification), None
                );
            }
        }

        #[unsafe(method(viewWillAppear:))]
        fn will_appear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewWillAppear: animated] };
            if let Some(panel) = self.inputView().and_then(|view| view.downcast::<KeyboardPanel>().ok()) {
                self.show(panel.ivars().source.get());
            }
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            if let Some(panel) = self.panel() {
                panel.ivars().visible.set(true);
                panel.ivars().revision.set(None);
                Permission::Keyboard.observe(self.hasFullAccess());
                self.capture(&panel);
            }
        }

        #[unsafe(method(viewWillDisappear:))]
        fn will_disappear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewWillDisappear: animated] };
            self.stop_deleting();
            if let Some(panel) = self.panel() { panel.ivars().visible.set(false); }
        }

        #[unsafe(method(pasteboardChanged:))]
        fn pasteboard_changed(&self, _: &NSNotification) {
            if let Some(panel) = self.panel() { self.capture(&panel); }
        }

        #[unsafe(method(refreshCards:))]
        fn refresh_cards(&self, _: &UIButton) {
            if let Some(panel) = self.panel() { self.show(panel.ivars().source.get()); }
        }

        #[unsafe(method(insertSpace:))]
        fn space(&self, _: &UIButton) {
            self.textDocumentProxy().insertText(&NSString::from_str(" "));
        }

        #[unsafe(method(deleteLast:))]
        fn delete(&self, _: &UIButton) {
            self.stop_deleting();
            self.textDocumentProxy().deleteBackward();
            let Some(panel) = self.panel() else {
                return;
            };
            let keyboard = Weak::new(self);
            let tick = RcBlock::new(move |_: NonNull<NSTimer>| {
                if let Some(keyboard) = keyboard.load() {
                    keyboard.textDocumentProxy().deleteBackward();
                }
            });
            let first_repeat = NSDate::dateWithTimeIntervalSinceNow(0.4);
            // The timer runs only on the main run loop, where UIKit delivers touch events.
            let timer = unsafe {
                NSTimer::initWithFireDate_interval_repeats_block(
                    NSTimer::alloc(),
                    &first_repeat,
                    0.08,
                    true,
                    &tick,
                )
            };
            // Touch tracking changes the run loop mode; common modes keep repeats firing.
            unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
            panel.ivars().delete_timer.replace(Some(timer));
        }

        #[unsafe(method(stopDeleting:))]
        fn stop_delete(&self, _: &UIButton) {
            self.stop_deleting();
        }

        #[unsafe(method(insertReturn:))]
        fn enter(&self, _: &UIButton) {
            self.textDocumentProxy().insertText(&NSString::from_str("\n"));
        }

    }
);

impl Keyboard {
    fn stop_deleting(&self) {
        if let Some(panel) = self.panel()
            && let Some(timer) = panel.ivars().delete_timer.borrow_mut().take()
        {
            timer.invalidate();
        }
    }

    fn panel(&self) -> Option<Retained<KeyboardPanel>> {
        self.inputView()?.downcast().ok()
    }

    fn capture(&self, panel: &KeyboardPanel) {
        if !panel.ivars().visible.get() || !self.hasFullAccess() {
            return;
        }
        let result = Store::open_shared().and_then(|store| {
            if !store
                .call::<Settings>(json!({"op": "state"}))?
                .keyboard_capture
            {
                return Ok(0);
            }
            let revision = clipboard::change_count();
            if panel.ivars().revision.replace(Some(revision)) == Some(revision) {
                return Ok(0);
            }
            let Some(item) = clipboard::read() else {
                if clipboard::has_supported_content() {
                    Permission::AutomaticPaste.observe(false);
                    return Err(
                        tr("无法自动读取剪贴板。请在 Clip.rs 的系统设置中允许从其他 App 粘贴。").into(),
                    );
                }
                return Ok(0);
            };
            let saved = store.save_from(vec![item], store.epoch()?, "keyboard", true, true)?;
            Permission::AutomaticPaste.observe(true);
            Ok(saved)
        });
        match result {
            Ok(saved) if saved > 0 => {
                let scrolled = panel
                    .ivars()
                    .gallery
                    .borrow()
                    .as_ref()
                    .is_some_and(|gallery| gallery.view.contentOffset().x > 32.0);
                if scrolled {
                    if let Some(button) = panel.ivars().new_items.borrow().as_ref() {
                        button.setHidden(false);
                    }
                } else {
                    self.show(panel.ivars().source.get());
                }
            }
            Err(error) => self.set_status(&error.to_string()),
            _ => {}
        }
    }

    fn apply_row(&self, row: Row) {
        let result = Store::open_shared_with_access(self.hasFullAccess()).and_then(|store| {
            let (kind, text) = if row.snippet {
                let entry: Snippet = store.call(json!({"op": "snippet", "id": row.id}))?;
                (entry.kind, entry.text)
            } else {
                let entry = store.detail(row.id)?;
                (entry.kind, entry.text)
            };
            match kind {
                Kind::Text => self
                    .textDocumentProxy()
                    .insertText(&NSString::from_str(&text.ok_or(tr("无法读取文本。"))?)),
                Kind::Image => {
                    if !self.hasFullAccess() {
                        return Err(tr("请在主 App 中复制该图片。").into());
                    }
                    let (bytes, uti) =
                        store.image_limited(row.id, row.snippet, false, Some(8 * 1024 * 1024))?;
                    clipboard::write_image(bytes, uti);
                    self.set_status(tr("图片已复制，在输入处选择粘贴。"));
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            self.set_status(&error.to_string());
        }
    }

    fn set_status(&self, text: &str) {
        if let Some(panel) = self
            .inputView()
            .and_then(|view| view.downcast::<KeyboardPanel>().ok())
            && let Some(label) = panel.ivars().status.borrow().as_ref()
        {
            label.setText(Some(&NSString::from_str(text)));
            label.setHidden(text.is_empty());
        }
    }

    fn show(&self, source: Source) {
        self.stop_deleting();
        let mtm = self.mtm();
        let Some(root) = self
            .inputView()
            .and_then(|view| view.downcast::<KeyboardPanel>().ok())
        else {
            return;
        };
        root.ivars().source.set(source);
        for subview in root.subviews().iter() {
            subview.removeFromSuperview();
        }
        root.setBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));

        let layout = stack(mtm, UILayoutConstraintAxis::Vertical, 7.0);
        super::pin(mtm, &root, &layout, 7.0);
        let header = stack(mtm, UILayoutConstraintAxis::Horizontal, 0.0);
        let spacer =
            || objc2_ui_kit::UIView::initWithFrame(objc2_ui_kit::UIView::alloc(mtm), CGRect::ZERO);
        let leading = spacer();
        let trailing = spacer();
        let full_access = self.hasFullAccess();
        let store = Store::open_shared_with_access(full_access);
        let collections = store
            .as_ref()
            .ok()
            .and_then(|store| store.collections().ok())
            .unwrap_or_default();
        let picker = self.source_menu(source, &collections);
        header.addArrangedSubview(&leading);
        header.addArrangedSubview(&picker);
        header.addArrangedSubview(&trailing);
        leading
            .widthAnchor()
            .constraintEqualToAnchor(&trailing.widthAnchor())
            .setActive(true);
        picker
            .widthAnchor()
            .constraintEqualToAnchor_multiplier(&header.widthAnchor(), 0.5)
            .setActive(true);
        header
            .heightAnchor()
            .constraintEqualToConstant(40.0)
            .setActive(true);
        layout.addArrangedSubview(&header);

        let status = label(mtm, "");
        status.setHidden(true);
        status.setNumberOfLines(2);
        root.ivars().status.replace(Some(status.clone()));
        layout.addArrangedSubview(&status);
        let new_items = self.button(tr("显示新条目"), None, sel!(refreshCards:), false);
        new_items.setHidden(true);
        root.ivars().new_items.replace(Some(new_items.clone()));
        layout.addArrangedSubview(&new_items);

        let gallery = store.and_then(|store| {
            let keyboard = Weak::new(self);
            Gallery::new(store, source, move |row| {
                if let Some(keyboard) = keyboard.load() {
                    keyboard.apply_row(row);
                }
            })
        });
        match gallery {
            Ok(gallery) => {
                gallery
                    .view
                    .heightAnchor()
                    .constraintEqualToConstant(HEIGHT)
                    .setActive(true);
                layout.addArrangedSubview(&gallery.view);
                root.ivars().gallery.replace(Some(gallery));
            }
            Err(error) => {
                layout.addArrangedSubview(&label(mtm, &error.to_string()));
                root.ivars().gallery.replace(None);
            }
        }
        let keys = stack(mtm, UILayoutConstraintAxis::Horizontal, 7.0);
        if self.needsInputModeSwitchKey() {
            let globe = self.button(
                tr("切换输入法"),
                Some("globe"),
                sel!(handleInputModeListFromView:withEvent:),
                false,
            );
            globe
                .widthAnchor()
                .constraintEqualToConstant(36.0)
                .setActive(true);
            keys.addArrangedSubview(&globe);
        }
        let space = self.button(tr("空格"), None, sel!(insertSpace:), false);
        let delete = self.button(tr("删除"), Some("delete.left"), sel!(deleteLast:), false);
        unsafe {
            delete.addTarget_action_forControlEvents(
                Some(&**self as &AnyObject),
                sel!(stopDeleting:),
                UIControlEvents::TouchUpInside
                    | UIControlEvents::TouchUpOutside
                    | UIControlEvents::TouchCancel
                    | UIControlEvents::TouchDragExit,
            );
        }
        let enter = self.button(tr("回车"), Some("return"), sel!(insertReturn:), true);
        delete
            .widthAnchor()
            .constraintEqualToConstant(52.0)
            .setActive(true);
        enter
            .widthAnchor()
            .constraintEqualToConstant(65.0)
            .setActive(true);
        keys.addArrangedSubview(&space);
        keys.addArrangedSubview(&delete);
        keys.addArrangedSubview(&enter);
        keys.heightAnchor()
            .constraintEqualToConstant(44.0)
            .setActive(true);
        layout.addArrangedSubview(&keys);
    }

    fn source_menu(&self, current: Source, collections: &[Collection]) -> Retained<UIButton> {
        let mtm = self.mtm();
        let history = [
            (Source::History(None), tr("全部"), "clock.arrow.circlepath"),
            (Source::History(Some(Kind::Text)), tr("文本"), "text.alignleft"),
            (Source::History(Some(Kind::Image)), tr("图片"), "photo"),
        ];
        let history_actions =
            history.map(|(source, title, icon)| self.source_action(source, title, icon, current));
        let collection_actions = std::iter::once(self.source_action(
            Source::Collection(None),
            tr("全部"),
            "folder",
            current,
        ))
        .chain(collections.iter().map(|item| {
            self.source_action(
                Source::Collection(Some(item.id)),
                &item.name,
                &item.icon,
                current,
            )
        }))
        .collect::<Vec<_>>();
        let menus = [
            submenu(mtm, tr("历史"), "clock.arrow.circlepath", &history_actions),
            submenu(mtm, tr("集合"), "folder", &collection_actions),
        ];
        let menu = UIMenu::menuWithTitle_children(
            &NSString::from_str(""),
            &NSArray::from_retained_slice(&menus),
            mtm,
        );
        let (title, icon) = match current {
            Source::History(None) => (tr("历史"), "clock.arrow.circlepath"),
            Source::History(Some(Kind::Text)) => (tr("历史 · 文本"), "text.alignleft"),
            Source::History(Some(Kind::Image)) => (tr("历史 · 图片"), "photo"),
            Source::Collection(None) => (tr("集合"), "folder"),
            Source::Collection(Some(id)) => collections
                .iter()
                .find(|item| item.id == id)
                .map_or((tr("集合"), "folder"), |item| {
                    (item.name.as_str(), item.icon.as_str())
                }),
        };
        let button = UIButton::buttonWithType(UIButtonType::System, mtm);
        let config = UIButtonConfiguration::plainButtonConfiguration(mtm);
        let icon = menu_icon(icon);
        config.setTitle(Some(&NSString::from_str(&format!("{title}  ⌄"))));
        config.setImage(Some(&icon));
        config.setImagePadding(6.0);
        config.setPreferredSymbolConfigurationForImage(Some(
            &UIImageSymbolConfiguration::configurationWithPointSize(15.0),
        ));
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Medium);
        config.setBaseForegroundColor(Some(&UIColor::labelColor()));
        let background = config.background();
        background.setBackgroundColor(Some(&UIColor::clearColor()));
        config.setBackground(&background);
        button.setConfiguration(Some(&config));
        if let Some(label) = button.titleLabel() {
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        }
        crate::native::label(&button, Some(title));
        let highlight = RcBlock::new(|button: NonNull<UIButton>| {
            let button = unsafe { button.as_ref() };
            if let Some(config) = button.configuration() {
                let color = if button.isHighlighted() {
                    UIColor::tertiarySystemFillColor()
                } else {
                    UIColor::clearColor()
                };
                let background = config.background();
                background.setBackgroundColor(Some(&color));
                config.setBackground(&background);
                button.setConfiguration(Some(&config));
            }
        });
        unsafe {
            button.setConfigurationUpdateHandler(std::ptr::from_ref(&*highlight).cast_mut());
        }
        button.setMenu(Some(&menu));
        button.setShowsMenuAsPrimaryAction(true);
        button
    }

    fn source_action(
        &self,
        source: Source,
        title: &str,
        icon: &str,
        current: Source,
    ) -> Retained<UIMenuElement> {
        let controller = Weak::new(self);
        let handler = RcBlock::new(move |_: NonNull<UIAction>| {
            if let Some(controller) = controller.load() {
                controller.show(source);
            }
        });
        let icon = menu_icon(icon);
        // UIKit invokes UIAction blocks on the main thread.
        let action = unsafe {
            UIAction::actionWithTitle_image_identifier_handler(
                &NSString::from_str(title),
                Some(&icon),
                None,
                std::ptr::from_ref(&*handler).cast_mut(),
                self.mtm(),
            )
        };
        if source == current {
            action.setState(UIMenuElementState::On);
        }
        action.into_super()
    }

    fn button(
        &self,
        title: &str,
        icon: Option<&str>,
        action: Sel,
        prominent: bool,
    ) -> Retained<UIButton> {
        let mtm = self.mtm();
        let button = UIButton::buttonWithType(UIButtonType::System, mtm);
        let configuration = UIButtonConfiguration::filledButtonConfiguration(mtm);
        configuration.setCornerStyle(UIButtonConfigurationCornerStyle::Medium);
        let background = if prominent {
            UIColor::systemBlueColor()
        } else {
            UIColor::systemBackgroundColor()
        };
        let foreground = if prominent {
            UIColor::whiteColor()
        } else {
            UIColor::labelColor()
        };
        configuration.setBaseBackgroundColor(Some(&background));
        configuration.setBaseForegroundColor(Some(&foreground));
        if let Some(icon) = icon {
            configuration.setImage(crate::native::symbol(icon).as_deref());
        } else {
            configuration.setTitle(Some(&NSString::from_str(title)));
        }
        button.setConfiguration(Some(&configuration));
        crate::native::label(&button, Some(title));
        // The controller owns the button and implements each supplied action selector.
        unsafe {
            button.addTarget_action_forControlEvents(
                Some(&**self as &AnyObject),
                action,
                if action == sel!(handleInputModeListFromView:withEvent:) {
                    UIControlEvents::AllTouchEvents
                } else if action == sel!(deleteLast:) {
                    UIControlEvents::TouchDown
                } else {
                    UIControlEvents::TouchUpInside
                },
            );
        }
        button
    }
}

fn menu_icon(icon: &str) -> Retained<UIImage> {
    if let Some(image) = crate::native::symbol(icon) {
        return image;
    }
    let mtm = crate::native::main_thread();
    let bounds = CGRect::new(CGPoint::ZERO, CGSize::new(20.0, 20.0));
    let emoji = UILabel::initWithFrame(UILabel::alloc(mtm), bounds);
    emoji.setText(Some(&NSString::from_str(
        icon.strip_prefix("emoji:").unwrap_or(icon),
    )));
    emoji.setTextAlignment(NSTextAlignment::Center);
    unsafe {
        emoji.setFont(Some(&UIFont::systemFontOfSize(16.0)));
    }
    let actions = RcBlock::new(move |_: NonNull<UIGraphicsImageRendererContext>| {
        emoji.drawTextInRect(bounds);
    });
    let renderer =
        UIGraphicsImageRenderer::initWithSize(UIGraphicsImageRenderer::alloc(), bounds.size);
    // The renderer calls the drawing block synchronously on this UIKit thread.
    unsafe { renderer.imageWithActions(std::ptr::from_ref(&*actions).cast_mut()) }
        .imageWithRenderingMode(UIImageRenderingMode::AlwaysOriginal)
}

fn submenu(
    mtm: MainThreadMarker,
    title: &str,
    icon: &str,
    children: &[Retained<UIMenuElement>],
) -> Retained<UIMenuElement> {
    let icon = menu_icon(icon);
    UIMenu::menuWithTitle_image_identifier_options_children(
        &NSString::from_str(title),
        Some(&icon),
        None,
        UIMenuOptions::empty(),
        &NSArray::from_retained_slice(children),
        mtm,
    )
    .into_super()
}

fn stack(
    mtm: MainThreadMarker,
    axis: UILayoutConstraintAxis,
    spacing: f64,
) -> Retained<UIStackView> {
    let stack = UIStackView::initWithFrame(UIStackView::alloc(mtm), CGRect::ZERO);
    stack.setAxis(axis);
    stack.setSpacing(spacing);
    stack
}

fn label(mtm: MainThreadMarker, title: &str) -> Retained<UILabel> {
    let label = UILabel::initWithFrame(UILabel::alloc(mtm), CGRect::ZERO);
    label.setText(Some(&NSString::from_str(title)));
    label.setNumberOfLines(3);
    label
}

pub fn register() {
    Keyboard::class();
}
