//! Start from Finder, the Dock or Spotlight, where no parent shell sets the folder, PATH and language.

use std::ffi::{c_char, CStr};
use std::path::Path;
use std::sync::atomic::Ordering;

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use crate::terminal::LOGIN_SHELLS;

const LOCALES: &str = "/usr/share/locale";

/// Called before any thread starts.
pub fn prepare() {
    let launched = std::os::unix::process::parent_id() == 1 && std::env::current_dir().is_ok_and(|d| d == Path::new("/"));
    if !launched {
        return;
    }
    // the login files set PATH
    LOGIN_SHELLS.store(true, Ordering::Relaxed);
    if let Some(Err(e)) = dirs::home_dir().map(std::env::set_current_dir) {
        log::warn!("cannot open the home folder: {e}");
    }
    let unset = |v: &str| std::env::var_os(v).is_none_or(|v| v.is_empty());
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().all(unset) {
        std::env::set_var("LANG", locale_name(&system_locale(), |l| Path::new(LOCALES).join(l).is_dir()));
    }
}

fn system_locale() -> String {
    // SAFETY: Foundation getters, the text is copied before the pool is drained
    autoreleasepool(|_| unsafe {
        let locale: *mut AnyObject = msg_send![class!(NSLocale), currentLocale];
        let id: *mut AnyObject = msg_send![locale, localeIdentifier];
        let text: *const c_char = msg_send![id, UTF8String];
        if text.is_null() {
            return String::new();
        }
        CStr::from_ptr(text).to_string_lossy().into_owned()
    })
}

/// `zh-Hans_CN@rg=dezzzz` is `zh_CN.UTF-8`. US English if that is not installed.
fn locale_name(id: &str, installed: impl Fn(&str) -> bool) -> String {
    let id = id.split('@').next().unwrap_or_default();
    let lang = id.split(['-', '_']).next().unwrap_or_default();
    let region = id.rsplit_once('_').map_or("", |(_, r)| r);
    Some(format!("{lang}_{region}.UTF-8")).filter(|l| installed(l)).unwrap_or_else(|| "en_US.UTF-8".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_names() {
        let installed = |l: &str| ["en_US.UTF-8", "de_DE.UTF-8", "zh_CN.UTF-8"].contains(&l);
        for (id, want) in [
            ("en_US@rg=dezzzz", "en_US.UTF-8"),
            ("de_DE", "de_DE.UTF-8"),
            ("zh-Hans_CN", "zh_CN.UTF-8"),
            ("en_DE", "en_US.UTF-8"),
            ("de", "en_US.UTF-8"),
            ("", "en_US.UTF-8"),
        ] {
            assert_eq!(locale_name(id, installed), want, "{id}");
        }
        assert!(!system_locale().is_empty());
    }
}
