//! Closing the window on macOS, where the app and its music go on without it. The window is only
//! hidden, so that it comes back the way it was.

use gpui_kit::{App, Window};

/// Hides the window. Says whether it did, or whether the window should close instead.
#[cfg(target_os = "macos")]
pub fn put_away(window: &mut Window, cx: &mut App) -> bool {
    let Some(native) = native(window) else {
        return false;
    };
    if window.is_fullscreen() {
        // Hiding it right away would leave its empty space behind.
        let left = left_fullscreen(&native, cx);
        window.toggle_fullscreen();
        cx.spawn(async move |_| {
            if left.await {
                native.orderOut(None);
            }
        })
        .detach();
    } else {
        // Later, because the system tells the app about it at once, which is busy right now.
        cx.spawn(async move |_| native.orderOut(None)).detach();
    }
    true
}

/// Elsewhere, an app without a window has nothing to show that it is there.
#[cfg(not(target_os = "macos"))]
pub fn put_away(_: &mut Window, _: &mut App) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn native(window: &Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the view exists as long as the window, and this is the main thread, like everything
    // that has a window.
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

/// Waits until the window is no longer full screen. Says no if that does not happen soon.
#[cfg(target_os = "macos")]
fn left_fullscreen(
    window: &objc2_app_kit::NSWindow,
    cx: &App,
) -> impl Future<Output = bool> + use<> {
    use std::{cell::Cell, ptr::NonNull, time::Duration};

    use block2::RcBlock;
    use objc2_app_kit::NSWindowDidExitFullScreenNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter};
    use tokio::sync::oneshot;

    /// The animation takes about a second.
    const PATIENCE: Duration = Duration::from_secs(4);

    let (sender, left) = oneshot::channel();
    let sender = Cell::new(Some(sender));
    let tell = RcBlock::new(move |_: NonNull<NSNotification>| {
        if let Some(sender) = sender.take() {
            let _ = sender.send(());
        }
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the window tells about this on the main thread, where the block is from.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidExitFullScreenNotification),
            Some(window),
            None,
            &tell,
        )
    };
    let patience = cx.background_executor().timer(PATIENCE);
    async move {
        let has_left = tokio::select! {
            left = left => left.is_ok(),
            _ = patience => false,
        };
        // SAFETY: this is what the center gave out for it.
        unsafe { center.removeObserver((*observer).as_ref()) };
        has_left
    }
}
