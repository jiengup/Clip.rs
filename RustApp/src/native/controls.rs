use super::{action, add_action, main_thread, modern_glass, symbol};
use nsh_platform_ios::{AppView, ComponentContext, NativeComponent};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_foundation::{CGAffineTransform, CGRect, CGSize};
use objc2_foundation::{NSArray, NSString};
use objc2_ui_kit::*;
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

pub fn register(app: &AppView) {
    app.register_component(
        "NativeMenuButton",
        Rc::new(|cx| Box::new(MenuButton::new(cx))),
    );
    app.register_component("NativeSegments", Rc::new(|cx| Box::new(Segments::new(cx))));
    app.register_component("NativeTabBar", Rc::new(|cx| Box::new(TabBar::new(cx))));
    app.register_component("NativeSwitch", Rc::new(|cx| Box::new(Switch::new(cx))));
    app.register_component(
        "NativeSelectableText",
        Rc::new(|cx| Box::new(SelectableText::new(cx))),
    );
}

struct MenuButton {
    view: Retained<UIButton>,
    context: ComponentContext,
    title: Option<String>,
    icon: Option<String>,
}
impl MenuButton {
    fn new(context: ComponentContext) -> Self {
        let view = UIButton::buttonWithType(UIButtonType::System, main_thread());
        view.setShowsMenuAsPrimaryAction(true);
        view.setPreferredMenuElementOrder(UIContextMenuConfigurationElementOrder::Fixed);
        let weak = Weak::new(&*view);
        let cx = context.clone();
        add_action(&view, UIControlEvents::PrimaryActionTriggered, move |_| {
            if weak.load().is_some_and(|button| button.menu().is_none()) {
                cx.emit("select", json!({"id": "press"}));
            }
        });
        let result = Self {
            view,
            context,
            title: None,
            icon: None,
        };
        result.configure();
        result
    }
    fn configure(&self) {
        let mtm = main_thread();
        let config = if self.title.is_some() {
            let config = UIButtonConfiguration::plainButtonConfiguration(mtm);
            config.setImagePlacement(NSDirectionalRectEdge::Trailing);
            config.setImagePadding(6.0);
            config
        } else if modern_glass() {
            UIButtonConfiguration::glassButtonConfiguration(mtm)
        } else {
            let config = UIButtonConfiguration::tintedButtonConfiguration(mtm);
            config.setBaseBackgroundColor(Some(&UIColor::secondarySystemFillColor()));
            config
        };
        config.setTitle(self.title.as_deref().map(NSString::from_str).as_deref());
        let color = if self.title.is_some() {
            UIColor::secondaryLabelColor()
        } else {
            UIColor::labelColor()
        };
        config.setBaseForegroundColor(Some(&color));
        config.setImage(self.icon.as_deref().and_then(symbol).as_deref());
        let size = if self.title.is_some() { 12.0 } else { 19.0 };
        config.setPreferredSymbolConfigurationForImage(Some(
            &UIImageSymbolConfiguration::configurationWithPointSize_weight(
                size,
                UIImageSymbolWeight::Medium,
            ),
        ));
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        config.setContentInsets(NSDirectionalEdgeInsets {
            top: 0.0,
            leading: 0.0,
            bottom: 0.0,
            trailing: 0.0,
        });
        self.view.setConfiguration(Some(&config));
    }
    fn set_menu(&self, items: Option<&Value>) {
        let actions = items
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let id = item["id"].as_str()?.to_owned();
                let label = item["label"].as_str()?;
                let context = self.context.clone();
                let icon = item["icon"].as_str().and_then(symbol);
                let action = action(label, icon.as_deref(), move |_| {
                    context.emit("select", json!({"id":id}))
                });
                if item["selected"] == true {
                    action.setState(UIMenuElementState::On);
                }
                Some(action.into_super())
            })
            .collect::<Vec<Retained<UIMenuElement>>>();
        let menu = (!actions.is_empty()).then(|| {
            UIMenu::menuWithTitle_children(
                &NSString::from_str(""),
                &NSArray::from_retained_slice(&actions),
                main_thread(),
            )
        });
        self.view.setMenu(menu.as_deref());
    }
}
impl NativeComponent for MenuButton {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "icon" => {
                self.icon = value.and_then(Value::as_str).map(str::to_owned);
                self.configure();
            }
            "title" => {
                self.title = value.and_then(Value::as_str).map(str::to_owned);
                self.configure();
            }
            "label" => super::label(&self.view, value.and_then(Value::as_str)),
            "disabled" => self
                .view
                .setEnabled(!value.and_then(Value::as_bool).unwrap_or_default()),
            "items" => self.set_menu(value),
            _ => {}
        }
    }
}

struct Segments {
    view: Retained<UISegmentedControl>,
    index: isize,
}
impl Segments {
    fn new(context: ComponentContext) -> Self {
        let view = UISegmentedControl::initWithFrame(
            UISegmentedControl::alloc(main_thread()),
            CGRect::ZERO,
        );
        let weak = Weak::new(&*view);
        add_action(&view, UIControlEvents::ValueChanged, move |_| {
            if let Some(view) = weak.load() {
                context.emit("select", json!({"index":view.selectedSegmentIndex()}));
            }
        });
        Self { view, index: 0 }
    }
}
impl NativeComponent for Segments {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "labels" => {
                self.view.removeAllSegments();
                for (index, label) in value
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .enumerate()
                {
                    self.view.insertSegmentWithTitle_atIndex_animated(
                        Some(&NSString::from_str(label)),
                        index,
                        false,
                    );
                }
            }
            "index" => self.index = value.and_then(Value::as_i64).unwrap_or_default() as isize,
            _ => return,
        }
        self.view.setSelectedSegmentIndex(self.index);
    }
}

struct Switch {
    view: Retained<UISwitch>,
    initialized: bool,
}
impl Switch {
    fn new(context: ComponentContext) -> Self {
        let view = UISwitch::initWithFrame(UISwitch::alloc(main_thread()), CGRect::ZERO);
        let weak = Weak::new(&*view);
        add_action(&view, UIControlEvents::ValueChanged, move |_| {
            if let Some(view) = weak.load() {
                context.emit("change", json!({"checked":view.isOn()}));
            }
        });
        Self {
            view,
            initialized: false,
        }
    }
}
impl NativeComponent for Switch {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "checked" => {
                let checked = value.and_then(Value::as_bool).unwrap_or_default();
                self.view.setOn_animated(
                    checked,
                    self.initialized
                        && self.view.window().is_some()
                        && !UIAccessibilityIsReduceMotionEnabled(),
                );
                self.initialized = true;
            }
            "label" => super::label(&self.view, value.and_then(Value::as_str)),
            "disabled" => self
                .view
                .setEnabled(!value.and_then(Value::as_bool).unwrap_or_default()),
            _ => {}
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ClipHistoryTabDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = ComponentContext]
    struct TabDelegate;
    unsafe impl NSObjectProtocol for TabDelegate {}
    unsafe impl UITabBarDelegate for TabDelegate {
        #[unsafe(method(tabBar:didSelectItem:))]
        fn select(&self, _: &UITabBar, item: &UITabBarItem) {
            self.ivars().emit("select", json!({"index":item.tag()}));
        }
    }
);
struct TabBar {
    view: Retained<UIView>,
    bar: Retained<UITabBar>,
    _delegate: Retained<TabDelegate>,
    index: isize,
}
impl TabBar {
    fn new(context: ComponentContext) -> Self {
        let mtm = main_thread();
        let view = UIView::initWithFrame(UIView::alloc(mtm), CGRect::ZERO);
        let bar = UITabBar::initWithFrame(UITabBar::alloc(mtm), CGRect::ZERO);
        let delegate = TabDelegate::alloc(mtm).set_ivars(context);
        // TabDelegate inherits NSObject's designated init.
        let delegate: Retained<TabDelegate> = unsafe { msg_send![super(delegate), init] };
        bar.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        view.addSubview(&bar);
        bar.setTranslatesAutoresizingMaskIntoConstraints(false);
        NSLayoutConstraint::activateConstraints(
            &NSArray::from_retained_slice(&[
                bar.leadingAnchor()
                    .constraintEqualToAnchor(&view.leadingAnchor()),
                bar.trailingAnchor()
                    .constraintEqualToAnchor(&view.trailingAnchor()),
                bar.centerYAnchor()
                    .constraintEqualToAnchor(&view.centerYAnchor()),
                bar.heightAnchor().constraintEqualToConstant(64.0),
            ]),
            mtm,
        );
        // Let UIKit lay out the symbols and labels together with its selection lens.
        if modern_glass() {
            // Scale the complete bar so the lens and its content keep the same geometry.
            bar.setTransform(CGAffineTransform {
                a: 1.12,
                d: 1.12,
                b: 0.0,
                c: 0.0,
                tx: 0.0,
                ty: 0.0,
            });
        }
        unsafe {
            bar.setTintColor(Some(&UIColor::systemBlueColor()));
        }
        bar.setItemPositioning(UITabBarItemPositioning::Fill);
        Self {
            view,
            bar,
            _delegate: delegate,
            index: 0,
        }
    }
}
impl NativeComponent for TabBar {
    fn view(&self) -> &UIView {
        &self.view
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        match name {
            "tabs" => {
                let mut tabs = Vec::new();
                let uses_glass = modern_glass();
                let symbol_configuration =
                    UIImageSymbolConfiguration::configurationWithPointSize_weight(
                        if uses_glass { 13.0 } else { 15.5 },
                        UIImageSymbolWeight::Medium,
                    );
                for (index, item) in value
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    let Some(title) = item["label"].as_str() else {
                        continue;
                    };
                    let image = item["icon"].as_str().and_then(|name| {
                        UIImage::systemImageNamed_withConfiguration(
                            &NSString::from_str(name),
                            Some(&symbol_configuration),
                        )
                    });
                    let tab = UITabBarItem::initWithTitle_image_tag(
                        UITabBarItem::alloc(main_thread()),
                        Some(&NSString::from_str(title)),
                        image.as_deref(),
                        index as isize,
                    );
                    if uses_glass {
                        tab.setImageInsets(UIEdgeInsets {
                            top: 5.0,
                            left: 0.0,
                            bottom: -5.0,
                            right: 0.0,
                        });
                    }
                    tabs.push(tab);
                }
                self.bar
                    .setItems_animated(Some(&NSArray::from_retained_slice(&tabs)), false);
            }
            "index" => self.index = value.and_then(Value::as_i64).unwrap_or_default() as isize,
            _ => return,
        }
        self.bar.setSelectedItem(
            self.bar
                .items()
                .and_then(|items| items.iter().find(|item| item.tag() == self.index))
                .as_deref(),
        );
    }
}

struct TextMeasure {
    context: ComponentContext,
    height: Cell<f64>,
}
define_class!(
    #[unsafe(super(UITextView, UIScrollView, UIView, UIResponder, NSObject))]
    #[name = "ClipHistorySelectableTextView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = TextMeasure]
    struct SelectableView;
    impl SelectableView {
        #[unsafe(method(layoutSubviews))]
        fn layout(&self) {
            let _: () = unsafe { msg_send![super(self), layoutSubviews] };
            let width = self.bounds().size.width;
            if width > 0.0 {
                let height = self.sizeThatFits(CGSize::new(width, f64::MAX)).height.ceil();
                if self.ivars().height.replace(height) != height {
                    self.ivars().context.set_size(width as f32, height as f32);
                }
            }
        }
    }
);
struct SelectableText(Retained<SelectableView>);
impl SelectableText {
    fn new(context: ComponentContext) -> Self {
        context.set_size(0.0, 24.0);
        let view = SelectableView::alloc(main_thread()).set_ivars(TextMeasure {
            context,
            height: Cell::new(0.0),
        });
        // UITextView's designated initializer uses a default text container when nil is passed.
        let view: Retained<SelectableView> = unsafe {
            msg_send![super(view), initWithFrame: CGRect::ZERO, textContainer: Option::<&NSTextContainer>::None]
        };
        view.setEditable(false);
        view.setSelectable(true);
        view.setScrollEnabled(false);
        view.setBackgroundColor(Some(&UIColor::clearColor()));
        view.setTextColor(Some(&UIColor::labelColor()));
        view.setFont(Some(&UIFont::preferredFontForTextStyle(unsafe {
            UIFontTextStyleBody
        })));
        view.setTextContainerInset(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        view.textContainer().setLineFragmentPadding(0.0);
        Self(view)
    }
}
impl NativeComponent for SelectableText {
    fn view(&self) -> &UIView {
        &self.0
    }
    fn set_prop(&mut self, name: &str, value: Option<&Value>) {
        if name == "body" {
            self.0.setText(
                value
                    .and_then(Value::as_str)
                    .map(NSString::from_str)
                    .as_deref(),
            );
            self.0.setNeedsLayout();
        }
    }
}
