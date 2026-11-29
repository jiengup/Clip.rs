use crate::store::app_group;
use objc2::AnyThread;
use objc2_foundation::{NSLocale, NSString, NSUserDefaults};
use std::sync::atomic::{AtomicU8, Ordering};

const KEY: &str = "cliprs.language";
static LANGUAGE: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Chinese,
    English,
}

impl Language {
    fn code(self) -> u8 {
        match self {
            Self::Chinese => 1,
            Self::English => 2,
        }
    }
}

pub fn choice() -> &'static str {
    let defaults = defaults();
    let choice = defaults.stringForKey(&NSString::from_str(KEY)).map(|value| value.to_string());
    match choice.as_deref() {
        Some("zh") => "zh",
        Some("en") => "en",
        _ => "system",
    }
}

pub fn refresh() -> Language {
    let language = match choice() {
        "zh" => Language::Chinese,
        "en" => Language::English,
        _ => {
            let languages = NSLocale::preferredLanguages();
            if languages.firstObject().is_some_and(|language| language.to_string().starts_with("zh")) {
                Language::Chinese
            } else {
                Language::English
            }
        }
    };
    LANGUAGE.store(language.code(), Ordering::Release);
    language
}

pub fn set_choice(choice: &str) -> Language {
    let defaults = defaults();
    let key = NSString::from_str(KEY);
    match choice {
        "zh" | "en" => {
            let value = NSString::from_str(choice);
            unsafe { defaults.setObject_forKey(Some(&value), &key) };
        }
        _ => defaults.removeObjectForKey(&key),
    }
    refresh()
}

fn defaults() -> objc2::rc::Retained<NSUserDefaults> {
    app_group()
        .and_then(|group| NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&group)))
        .unwrap_or_else(NSUserDefaults::standardUserDefaults)
}

pub fn is_english() -> bool {
    LANGUAGE.load(Ordering::Acquire) == Language::English.code()
}

pub fn tr(chinese: &'static str) -> &'static str {
    if !is_english() {
        return chinese;
    }
    english(chinese)
}

fn english(chinese: &'static str) -> &'static str {
    const CATALOG: &str = include_str!("../../../resources/ios/en.tsv");
    for line in CATALOG.lines() {
        if let Some((key, value)) = line.split_once('\t')
            && key == chinese {
            return value;
        }
    }
    chinese
}
