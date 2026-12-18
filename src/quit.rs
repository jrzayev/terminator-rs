//! Route Cmd+Q, Quit in the Dock and a logout through the close confirmation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{class, ffi, msg_send, sel};

const CANCEL: usize = 0;
const NOW: usize = 1;

static ASK: AtomicBool = AtomicBool::new(false);
static ON_QUIT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Whether quitting has to be confirmed first.
pub fn set_ask(ask: bool) {
    ASK.store(ask, Ordering::Relaxed);
}

extern "C" fn should_terminate(_this: *mut AnyObject, _cmd: Sel, app: *mut AnyObject) -> usize {
    match ON_QUIT.get() {
        Some(on_quit) if ASK.load(Ordering::Relaxed) => {
            on_quit();
            // the question is invisible while the application is hidden
            let _: () = unsafe { msg_send![app, activateIgnoringOtherApps: true] };
            CANCEL
        }
        _ => NOW,
    }
}

/// Add `applicationShouldTerminate:` to the application delegate, winit does not have it.
pub fn install(on_quit: impl Fn() + Send + Sync + 'static) {
    let _ = ON_QUIT.set(Box::new(on_quit));
    // SAFETY: called on the main thread; the signature matches the type encoding
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        if delegate.is_null() {
            log::warn!("no application delegate, Cmd+Q does not ask");
            return;
        }
        let imp: Imp = std::mem::transmute(should_terminate as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize);
        let class = ffi::object_getClass(delegate.cast());
        ffi::class_addMethod(class.cast_mut(), sel!(applicationShouldTerminate:).as_ptr(), Some(imp), c"Q@:@".as_ptr());
    }
}
