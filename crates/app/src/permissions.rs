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

    pub fn verified(self) -> bool {
        shared_defaults()
            .is_some_and(|defaults| defaults.boolForKey(&NSString::from_str(self.key())))
    }

    pub fn observe(self, successful: bool) {
        if let Some(defaults) = shared_defaults() {
            let key = NSString::from_str(self.key());
            if successful {
                defaults.setBool_forKey(true, &key);
            } else {
                defaults.removeObjectForKey(&key);
            }
        }
    }
}

fn shared_defaults() -> Option<objc2::rc::Retained<NSUserDefaults>> {
    let group = app_group()?;
    NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&group))
}
