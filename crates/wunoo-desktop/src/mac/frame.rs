//! The bar above a window, in the colour of what is below it.

use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSColor, NSView};
use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};
use slint::winit_030::winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    platform::macos::WindowExtMacOS,
    window::Window,
};

/// How much room there is on the screen with the menu, in the measure of windows. A Mac makes a window that is
/// larger than that smaller by itself, and what is drawn in it does not always follow.
pub fn room() -> (f32, f32) {
    let all = CGDisplayBounds(CGMainDisplayID()).size;
    (all.width as f32, all.height as f32)
}

/// Red, green and blue. The words on it a Mac chooses itself.
pub fn colour(w: &Window, bar: [u8; 3], _words: [u8; 3]) {
    let Ok(RawWindowHandle::AppKit(h)) = w.window_handle().map(|h| h.as_raw()) else { return };
    if MainThreadMarker::new().is_none() {
        return;
    }
    // SAFETY: it is there as long as the window is, and this is its thread.
    let Some(view) = (unsafe { Retained::retain(h.ns_view.as_ptr().cast::<NSView>()) }) else { return };
    let Some(window) = view.window() else { return };
    let [r, g, b] = bar.map(|c| f64::from(c) / 255.);
    window.setTitlebarAppearsTransparent(true);
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.)));
}

/// A window that draws its own shadow. A Mac would put another around that one.
pub fn bare(w: &Window) {
    w.set_has_shadow(false);
}

/// Where the mouse is in what is drawn in it, in dots, also while something is dragged.
pub fn pointer(w: &Window) -> Option<(f32, f32)> {
    let Ok(RawWindowHandle::AppKit(h)) = w.window_handle().map(|h| h.as_raw()) else { return None };
    MainThreadMarker::new()?;
    // SAFETY: as above.
    let view = unsafe { Retained::retain(h.ns_view.as_ptr().cast::<NSView>()) }?;
    let at = view.convertPoint_fromView(view.window()?.mouseLocationOutsideOfEventStream(), None);
    let y = if view.isFlipped() { at.y } else { view.bounds().size.height - at.y };
    let dots = w.scale_factor();
    Some(((at.x * dots) as f32, (y * dots) as f32))
}
