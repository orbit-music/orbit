//! The Dock icon while developing. A finished app has it in its bundle, but `cargo run` has none.

#[cfg(all(target_os = "macos", debug_assertions))]
pub fn show() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let icon = NSData::with_bytes(include_bytes!("../../assets/mac/icon.icns"));
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let icon = NSImage::initWithData(NSImage::alloc(), &icon);
    // SAFETY: only leaving out the image might be a problem, and then nothing is set.
    if icon.is_some() {
        unsafe {
            NSApplication::sharedApplication(main_thread).setApplicationIconImage(icon.as_deref())
        };
    }
}

#[cfg(not(all(target_os = "macos", debug_assertions)))]
pub fn show() {}
