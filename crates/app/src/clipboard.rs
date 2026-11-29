use crate::{i18n::tr, store::{ClipboardItem, Result, Store}};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::CGSize;
use objc2_foundation::{
    NSArray, NSAttributedString, NSData, NSError, NSItemProvider, NSProgress, NSSecureCoding,
    NSString, NSURL,
};
use objc2_ui_kit::{
    UIButtonConfigurationCornerStyle, UIColor, UIImage, UIPasteConfiguration,
    UIPasteConfigurationSupporting, UIPasteControl, UIPasteControlConfiguration,
    UIPasteControlDisplayMode, UIPasteboard, UIResponder, UIView,
};
use std::sync::{Arc, Mutex};

const IMAGE_TYPES: [&str; 7] = [
    "public.png",
    "public.jpeg",
    "public.heic",
    "public.heif",
    "com.compuserve.gif",
    "public.tiff",
    "org.webmproject.webp",
];
const TEXT_TYPES: [&str; 5] = [
    "public.utf8-plain-text",
    "public.utf16-external-plain-text",
    "public.utf16-plain-text",
    "public.plain-text",
    "public.text",
];

type PasteCompletion = Arc<dyn Fn(Result<usize>, usize) + Send + Sync>;

struct PasteTargetState {
    source: &'static str,
    completion: PasteCompletion,
}

define_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[name = "ClipHistoryRustPasteTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = PasteTargetState]
    struct PasteTarget;

    impl PasteTarget {
        #[unsafe(method(pasteItemProviders:))]
        fn paste_item_providers(&self, providers: &NSArray<NSItemProvider>) {
            let target = self.ivars();
            let completion = target.completion.clone();
            let result = Store::open_default().and_then(|store| Ok((store.epoch()?, store)));
            match result {
                Ok((epoch, store)) => {
                    let source = target.source;
                    load_items(providers, move |items, failed| {
                        let result = store.save_from(items, epoch, source, false, true);
                        completion(result, failed);
                    });
                }
                Err(error) => completion(Err(error), 0),
            }
        }
    }
);

pub(crate) struct PasteControl {
    pub control: Retained<UIPasteControl>,
    target: Retained<PasteTarget>,
}

impl PasteControl {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        source: &'static str,
        on_paste: PasteCompletion,
    ) -> Self {
        let target = PasteTarget::alloc(mtm).set_ivars(PasteTargetState {
            source,
            completion: on_paste,
        });
        let target: Retained<PasteTarget> = unsafe { msg_send![super(target), init] };
        let types = NSArray::from_retained_slice(&[
            NSString::from_str("public.image"),
            NSString::from_str("public.plain-text"),
        ]);
        let accepted = UIPasteConfiguration::initWithAcceptableTypeIdentifiers(
            UIPasteConfiguration::alloc(mtm),
            &types,
        );
        target.setPasteConfiguration(Some(&accepted));
        let config = UIPasteControlConfiguration::new(mtm);
        config.setDisplayMode(UIPasteControlDisplayMode::IconOnly);
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        config.setBaseBackgroundColor(Some(&UIColor::secondarySystemBackgroundColor()));
        config.setBaseForegroundColor(Some(&UIColor::labelColor()));
        let control = UIPasteControl::initWithConfiguration(UIPasteControl::alloc(mtm), &config);
        control.setTarget(Some(ProtocolObject::from_ref(&***target)));
        let title = NSString::from_str(tr("从剪贴板导入"));
        unsafe {
            let _: () = msg_send![&*control, setAccessibilityLabel: &*title];
            let _: () = msg_send![&*control, setAccessibilityIdentifier: &*NSString::from_str("clipboard-import")];
        }
        Self { control, target }
    }

    pub(crate) fn into_view(self) -> Retained<UIPasteControl> {
        // UIPasteControl keeps its target weakly. The hidden view owns the
        // responder for exactly as long as the paste control is mounted.
        self.target.setHidden(true);
        self.control.addSubview(&self.target);
        self.control
    }
}

struct Pending {
    items: Vec<Option<ClipboardItem>>,
    remaining: usize,
}

pub(crate) fn load_items(
    providers: &NSArray<NSItemProvider>,
    finish: impl FnOnce(Vec<ClipboardItem>, usize) + Send + 'static,
) {
    load_slots(providers, move |slots| {
        let count = slots.len();
        let items: Vec<_> = slots.into_iter().flatten().collect();
        let failed = count - items.len();
        finish(items, failed);
    });
}

pub(crate) fn load_slots(
    providers: &NSArray<NSItemProvider>,
    finish: impl FnOnce(Vec<Option<ClipboardItem>>) + Send + 'static,
) {
    let count = providers.count();
    if count == 0 {
        finish(Vec::new());
        return;
    }
    let pending = Arc::new(Mutex::new((
        Pending {
            items: vec![None; count],
            remaining: count,
        },
        Some(finish),
    )));
    for (index, provider) in providers.iter().enumerate() {
        let pending = pending.clone();
        load_item(&provider, move |item| {
            let mut batch = pending.lock().unwrap();
            batch.0.items[index] = item;
            batch.0.remaining -= 1;
            if batch.0.remaining == 0 {
                let items = std::mem::take(&mut batch.0.items);
                let finish = batch.1.take().expect("one completion per item provider");
                drop(batch);
                finish(items);
            }
        });
    }
}

fn load_item(
    provider: &NSItemProvider,
    finish: impl Fn(Option<ClipboardItem>) + Send + Sync + 'static,
) {
    let identifiers: Vec<_> = provider
        .registeredTypeIdentifiers()
        .iter()
        .map(|id| id.to_string())
        .collect();
    let contains = |uti: &str| identifiers.iter().any(|identifier| identifier == uti);
    if let Some(uti) = IMAGE_TYPES.into_iter().find(|uti| contains(uti)) {
        load_data(provider, uti, move |bytes| {
            finish(bytes.and_then(|bytes| image_item(bytes, uti)))
        });
        return;
    }
    if let Some(uti) = TEXT_TYPES.into_iter().find(|uti| contains(uti)) {
        if matches!(uti, "public.plain-text" | "public.text") {
            load_generic_text(provider, uti, finish);
            return;
        }

        load_data(provider, uti, move |bytes| {
            finish(
                bytes
                    .and_then(|bytes| decode_text(bytes, uti))
                    .map(ClipboardItem::Text),
            );
        });
    } else if can_load(provider, NSString::class()) {
        load_object(provider, NSString::class(), move |object| {
            finish(
                object
                    .and_then(|value| value.downcast_ref::<NSString>())
                    .map(|value| ClipboardItem::Text(value.to_string())),
            );
        });
    } else if contains("public.url") && can_load(provider, NSURL::class()) {
        load_object(provider, NSURL::class(), move |object| {
            finish(
                object
                    .and_then(|value| value.downcast_ref::<NSURL>())
                    .and_then(|url| url.absoluteString())
                    .map(|value| ClipboardItem::Text(value.to_string())),
            );
        });
    } else if can_load(provider, UIImage::class()) {
        load_object(provider, UIImage::class(), move |object| {
            finish(
                object
                    .and_then(|value| value.downcast_ref::<UIImage>())
                    .and_then(|image| image.png_representation())
                    .and_then(|data| image_item(data.to_vec(), "public.png")),
            );
        });
    } else {
        finish(None);
    }
}

fn load_generic_text(
    provider: &NSItemProvider,
    uti: &str,
    finish: impl Fn(Option<ClipboardItem>) + Send + Sync + 'static,
) {
    let handler = RcBlock::new(
        move |object: *mut ProtocolObject<dyn NSSecureCoding>, _error: *mut NSError| {
            let item = unsafe { object.cast::<AnyObject>().as_ref() };
            let text = item.and_then(|item| {
                if let Some(text) = item.downcast_ref::<NSString>() {
                    Some(text.to_string())
                } else if let Some(text) = item.downcast_ref::<NSAttributedString>() {
                    Some(text.string().to_string())
                } else if let Some(data) = item.downcast_ref::<NSData>() {
                    String::from_utf8(data.to_vec()).ok()
                } else {
                    None
                }
            });
            finish(text.map(ClipboardItem::Text));
        },
    );
    // UIKit share providers may publish an NSString under this general
    // identifier without providing a byte representation for it.
    #[allow(deprecated)]
    unsafe {
        provider.loadItemForTypeIdentifier_options_completionHandler(
            &NSString::from_str(uti),
            None,
            std::ptr::from_ref(&*handler).cast_mut(),
        );
    }
}

fn can_load(provider: &NSItemProvider, class: &AnyClass) -> bool {
    // Each class passed from load_item implements NSItemProviderReading on iOS.
    unsafe { msg_send![provider, canLoadObjectOfClass: class] }
}

fn load_object(
    provider: &NSItemProvider,
    class: &AnyClass,
    finish: impl Fn(Option<&AnyObject>) + Send + Sync + 'static,
) {
    let handler = RcBlock::new(move |object: *mut AnyObject, _error: *mut NSError| {
        // The provider owns the object for the callback's duration.
        finish(unsafe { object.as_ref() });
    });
    // This is Foundation's typed loadObjectOfClass:completionHandler: API.
    let _: Retained<NSProgress> =
        unsafe { msg_send![provider, loadObjectOfClass: class, completionHandler: &*handler] };
}

fn load_data(
    provider: &NSItemProvider,
    uti: &'static str,
    finish: impl Fn(Option<Vec<u8>>) + Send + Sync + 'static,
) {
    let handler = RcBlock::new(move |data: *mut NSData, _error: *mut NSError| {
        // The provider keeps NSData alive for the duration of the callback.
        finish(unsafe { data.as_ref() }.map(NSData::to_vec));
    });
    unsafe {
        provider.loadDataRepresentationForTypeIdentifier_completionHandler(
            &NSString::from_str(uti),
            &handler,
        );
    }
}

fn decode_text(bytes: Vec<u8>, uti: &str) -> Option<String> {
    if !uti.contains("utf16") {
        return String::from_utf8(bytes).ok();
    }
    let (bytes, little_endian) = match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] => (rest, true),
        [0xfe, 0xff, rest @ ..] => (rest, false),
        bytes => (bytes, true),
    };
    let (words, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let words: Vec<_> = words
        .iter()
        .map(|&word| {
            if little_endian {
                u16::from_le_bytes(word)
            } else {
                u16::from_be_bytes(word)
            }
        })
        .collect();
    String::from_utf16(&words).ok()
}

pub fn image_item(bytes: Vec<u8>, uti: &str) -> Option<ClipboardItem> {
    let image = UIImage::imageWithData(&NSData::with_bytes(&bytes))?;
    let size = unsafe { image.size() };
    let scale = unsafe { image.scale() };
    let thumbnail = image
        .imageByPreparingThumbnailOfSize(CGSize::new(160.0, 160.0))
        .and_then(|thumbnail| thumbnail.png_representation())
        .map(|data| data.to_vec());
    Some(ClipboardItem::Image {
        bytes,
        thumbnail,
        uti: uti.into(),
        width: (size.width * scale) as u32,
        height: (size.height * scale) as u32,
    })
}

pub(crate) fn on_main<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    if MainThreadMarker::new().is_some() {
        return work();
    }
    let mut result = None;
    DispatchQueue::main().exec_sync(|| result = Some(work()));
    result.expect("the main queue executes synchronously")
}

pub fn change_count() -> isize {
    on_main(|| unsafe { UIPasteboard::generalPasteboard().changeCount() })
}

pub fn has_supported_content() -> bool {
    on_main(|| {
        let board = UIPasteboard::generalPasteboard();
        unsafe { board.hasImages() || board.hasStrings() }
    })
}

pub fn read() -> Option<ClipboardItem> {
    let item = on_main(|| {
        let board = UIPasteboard::generalPasteboard();
        // Appearance and count reads stay separate from the permission-gated payload read.
        if unsafe { board.hasImages() } {
            for uti in IMAGE_TYPES {
                if let Some(data) = board.dataForPasteboardType(&NSString::from_str(uti)) {
                    return Some(Ok((data.to_vec(), uti)));
                }
            }
            return unsafe { board.image() }
                .and_then(|image| image.png_representation())
                .map(|data| Ok((data.to_vec(), "public.png")));
        }
        unsafe { board.string() }.map(|text| Err(text.to_string()))
    })?;
    match item {
        Ok((bytes, uti)) => image_item(bytes, uti),
        Err(text) => Some(ClipboardItem::Text(text)),
    }
}

pub fn write_text(text: String) -> isize {
    on_main(move || unsafe {
        let board = UIPasteboard::generalPasteboard();
        board.setString(Some(&NSString::from_str(&text)));
        board.changeCount()
    })
}

pub fn write_image(bytes: Vec<u8>, uti: String) -> isize {
    on_main(move || {
        let board = UIPasteboard::generalPasteboard();
        board.setData_forPasteboardType(&NSData::with_bytes(&bytes), &NSString::from_str(&uti));
        unsafe { board.changeCount() }
    })
}

pub(crate) fn convert_png(bytes: &[u8]) -> Result<Vec<u8>> {
    UIImage::imageWithData(&NSData::with_bytes(bytes))
        .and_then(|image| image.png_representation())
        .map(|data| data.to_vec())
        .ok_or_else(|| tr("无法转换图片。").into())
}
