use crate::store::app_group;
use objc2::AnyThread;
use objc2_foundation::{NSString, NSUserDefaults};

#[derive(Clone, Copy)]
pub enum Permission {
    Keyboard,
    AutomaticPaste,
}

impl Permission {
    fn key(self) -> &'static str {
        match self {
            Self::Keyboard => "clipboard.lastObservedKeyboardFullAccess",
            Self::AutomaticPaste => "clipboard.lastObservedAutomaticPaste",
        }
    }

    pub fn observed(self) -> Option<bool> {
        let defaults = shared_defaults()?;
        let key = NSString::from_str(self.key());
        defaults.objectForKey(&key)?;
        Some(defaults.boolForKey(&key))
    }

    pub fn observe(self, successful: bool) {
        if let Some(defaults) = shared_defaults() {
            let key = NSString::from_str(self.key());
            defaults.setBool_forKey(successful, &key);
        }
    }
}

fn shared_defaults() -> Option<objc2::rc::Retained<NSUserDefaults>> {
    let group = app_group()?;
    NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&group))
}
