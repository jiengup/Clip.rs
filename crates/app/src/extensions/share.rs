use crate::{
    i18n::{self, tr},
    clipboard::load_slots,
    native::{add_action, main_thread},
    store::{ClipboardItem, Store},
};
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::NSObject,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSExtensionItem, NSItemProvider, NSString};
use objc2_ui_kit::*;
use std::cell::RefCell;

struct Attachment {
    provider: Retained<NSItemProvider>,
    fallback_text: Option<String>,
}

struct Batch {
    store: Store,
    epoch: i64,
    attachments: Vec<Attachment>,
    standalone: Vec<ClipboardItem>,
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[name = "ClipHistorySharePanel"]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Batch>>]
    struct SharePanel;
);

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "ClipHistoryRustShare"]
    #[thread_kind = MainThreadOnly]
    struct Share;

    impl Share {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            let view = SharePanel::alloc(self.mtm()).set_ivars(RefCell::new(None));
            let view: Retained<SharePanel> = unsafe { msg_send![super(view), initWithFrame: CGRect::ZERO] };
            self.setView(Some(&view));
        }

        #[unsafe(method(viewDidAppear:))]
        fn did_appear(&self, animated: bool) {
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            i18n::refresh();
            if let Some(view) = self.panel() && view.tag() == 0 {
                view.setTag(1);
                self.begin();
            }
        }
    }
);

impl Share {
    fn panel(&self) -> Option<Retained<SharePanel>> {
        self.view()?.downcast().ok()
    }

    fn draw(&self, message: &str, busy: bool, retry: bool) {
        let mtm = self.mtm();
        let Some(root) = self.view() else {
            return;
        };
        root.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
        for subview in root.subviews().iter() {
            subview.removeFromSuperview();
        }
        let stack = UIStackView::initWithFrame(UIStackView::alloc(mtm), CGRect::ZERO);
        stack.setAxis(UILayoutConstraintAxis::Vertical);
        stack.setSpacing(16.0);
        root.addSubview(&stack);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        stack
            .centerXAnchor()
            .constraintEqualToAnchor(&root.centerXAnchor())
            .setActive(true);
        stack
            .centerYAnchor()
            .constraintEqualToAnchor(&root.centerYAnchor())
            .setActive(true);
        stack
            .widthAnchor()
            .constraintEqualToAnchor_constant(&root.widthAnchor(), -48.0)
            .setActive(true);

        let label = UILabel::initWithFrame(UILabel::alloc(mtm), CGRect::ZERO);
        label.setText(Some(&NSString::from_str(message)));
        label.setTextAlignment(NSTextAlignment::Center);
        label.setNumberOfLines(0);
        stack.addArrangedSubview(&label);
        if busy {
            let spinner = UIActivityIndicatorView::initWithActivityIndicatorStyle(
                UIActivityIndicatorView::alloc(mtm),
                UIActivityIndicatorViewStyle::Medium,
            );
            spinner.startAnimating();
            stack.addArrangedSubview(&spinner);
        } else {
            if retry {
                stack.addArrangedSubview(&self.button(tr("重试未保存的条目"), Self::save));
            }
            stack.addArrangedSubview(&self.button(tr("完成"), Self::finish));
        }
    }

    fn button(&self, title: &str, perform: fn(&Share)) -> Retained<UIButton> {
        let button = UIButton::buttonWithType(UIButtonType::System, self.mtm());
        button.setTitle_forState(Some(&NSString::from_str(title)), UIControlState::Normal);
        let controller = Weak::new(self);
        add_action(&button, UIControlEvents::TouchUpInside, move |_| {
            if let Some(controller) = controller.load() {
                perform(&controller);
            }
        });
        button
    }

    fn begin(&self) {
        let Some(context) = self.extensionContext() else {
            self.draw(tr("无法读取分享内容。"), false, false);
            return;
        };
        let store = match Store::open_shared() {
            Ok(store) => store,
            Err(error) => {
                self.draw(&error.to_string(), false, false);
                return;
            }
        };
        let epoch = match store.epoch() {
            Ok(epoch) => epoch,
            Err(error) => {
                self.draw(&error.to_string(), false, false);
                return;
            }
        };
        let mut attachments = Vec::new();
        let mut standalone = Vec::new();
        for item in context
            .inputItems()
            .iter()
            .filter_map(|item| item.downcast::<NSExtensionItem>().ok())
        {
            let text = item
                .attributedContentText()
                .map(|text| text.string().to_string());
            if let Some(items) = item.attachments().filter(|items| items.count() > 0) {
                let fallback = text.filter(|_| items.count() == 1);
                attachments.extend(items.iter().map(|provider| Attachment {
                    provider,
                    fallback_text: fallback.clone(),
                }));
            } else if let Some(text) = text {
                standalone.push(ClipboardItem::Text(text));
            }
        }
        if attachments.is_empty() && standalone.is_empty() {
            self.draw(tr("没有可保存的文字或图片。"), false, false);
        } else if let Some(panel) = self.panel() {
            panel.ivars().replace(Some(Batch {
                store,
                epoch,
                attachments,
                standalone,
            }));
            self.save();
        }
    }

    fn save(&self) {
        let Some(mut batch) = self.panel().and_then(|panel| panel.ivars().take()) else {
            return;
        };
        self.draw(tr("正在保存到 Clip.rs…"), true, false);
        let providers = NSArray::from_retained_slice(
            &batch
                .attachments
                .iter()
                .map(|item| item.provider.clone())
                .collect::<Vec<_>>(),
        );
        let fallbacks: Vec<_> = batch
            .attachments
            .iter()
            .map(|item| item.fallback_text.clone())
            .collect();
        let standalone = std::mem::take(&mut batch.standalone);
        let store = batch.store.clone();
        let epoch = batch.epoch;
        let state = MainThreadBound::new((Weak::new(self), batch), self.mtm());
        load_slots(&providers, move |slots| {
            let mut failed = Vec::new();
            let mut items = Vec::new();
            for (index, (item, fallback)) in slots.into_iter().zip(fallbacks).enumerate() {
                if let Some(item) = item.or_else(|| fallback.map(ClipboardItem::Text)) {
                    items.push(item);
                } else {
                    failed.push(index);
                }
            }
            items.extend(standalone.iter().cloned());
            let result = store.save_from(items, epoch, "share", false, true);
            DispatchQueue::main().exec_async(move || {
                let (controller, mut batch) = state.into_inner(main_thread());
                let Some(controller) = controller.load() else {
                    return;
                };
                let Some(panel) = controller.panel() else {
                    return;
                };
                match result {
                    Ok(_) if failed.is_empty() => controller.finish(),
                    Ok(_) => {
                        let count = failed.len();
                        batch.attachments = batch
                            .attachments
                            .into_iter()
                            .enumerate()
                            .filter_map(|(index, item)| {
                                failed.binary_search(&index).is_ok().then_some(item)
                            })
                            .collect();
                        panel.ivars().replace(Some(batch));
                        controller.draw(
                            &if i18n::is_english() {
                                format!("{count} items were not saved. Some shared content is temporarily unavailable.")
                            } else {
                                format!("{count} 项未保存。部分来源内容暂时无法读取。")
                            },
                            false,
                            true,
                        );
                    }
                    Err(error) => {
                        batch.standalone = standalone;
                        panel.ivars().replace(Some(batch));
                        controller.draw(&error.to_string(), false, true);
                    }
                }
            });
        });
    }

    fn finish(&self) {
        if let Some(context) = self.extensionContext() {
            // The action saves data locally and has no results to return to the source app.
            unsafe {
                context.completeRequestReturningItems_completionHandler(None, None);
            }
        }
    }
}

pub fn register() {
    Share::class();
}
