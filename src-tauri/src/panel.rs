//! Floating panels: small windows that sit above other apps, including a
//! full-screen call, and can be clicked without taking the keyboard from it.
//!
//! On macOS only a "non-activating" NSPanel can do that, and Tauri only makes
//! NSWindows. So the popup is built as a hidden Tauri window, and its page is
//! moved into a panel of our own. The Tauri window stays hidden and keeps the
//! page's commands and events working. Turning Tauri's window itself into a
//! panel (by changing its class) isn't safe: AppKit observes the window, and
//! throws when that window is freed.
//!
//! Points, with the origin at the main screen's top left, as Tauri uses.

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Opens `page` (such as `index.html#overlay`) as a floating panel.
pub fn open<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    page: &str,
    title: &str,
    frame: Frame,
    corner_radius: f64,
) {
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(frame.w, frame.h)
        .position(frame.x, frame.y)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .accept_first_mouse(true)
        .visible(false)
        .build();
    if let Ok(w) = built {
        float(&w, frame, corner_radius);
    }
}

#[cfg(target_os = "macos")]
pub use macos::{close, drag, float, frame, hide, mouse_down, set_frame, show};
#[cfg(not(target_os = "macos"))]
pub use plain::{close, drag, float, frame, hide, mouse_down, set_frame, show};

/// Moves the panel with the mouse until its button is released.
#[tauri::command]
pub async fn drag_popup<R: Runtime>(window: WebviewWindow<R>) {
    drag(&window);
    if window.label() != crate::overlay::WINDOW {
        return;
    }
    // macOS moves the window by itself and doesn't say when it's let go.
    while mouse_down(window.app_handle()) {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    crate::overlay::dropped(window.app_handle());
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::time::Duration;

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSColor, NSEvent, NSEventModifierFlags, NSEventType, NSPanel, NSScreen,
        NSStatusWindowLevel, NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    use super::*;

    thread_local! {
        /// Open panels by window label. Only touched on the main thread.
        static PANELS: RefCell<HashMap<String, Retained<NSPanel>>> = RefCell::default();
    }

    /// Runs `f` on the main thread and waits for its answer. Never call this
    /// holding a lock the main thread may want.
    fn on_main<R: Runtime, T: Send + 'static>(
        app: &AppHandle<R>,
        f: impl FnOnce(MainThreadMarker) -> T + Send + 'static,
    ) -> Option<T> {
        if let Some(mtm) = MainThreadMarker::new() {
            return Some(f(mtm));
        }
        let (tx, rx) = mpsc::channel();
        app.run_on_main_thread(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let _ = tx.send(f(mtm));
            }
        })
        .ok()?;
        rx.recv_timeout(Duration::from_secs(5)).ok()
    }

    fn panel(label: &str) -> Option<Retained<NSPanel>> {
        PANELS.with_borrow(|p| p.get(label).cloned())
    }

    /// AppKit measures from the bottom left of the main screen.
    fn main_height(mtm: MainThreadMarker) -> f64 {
        NSScreen::screens(mtm)
            .firstObject()
            .map_or(0.0, |s| s.frame().size.height)
    }

    fn to_rect(f: Frame, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(f.x, height - f.y - f.h), NSSize::new(f.w, f.h))
    }

    /// Moves the page of `window` into a new panel and shows it.
    pub fn float<R: Runtime>(window: &WebviewWindow<R>, frame: Frame, corner_radius: f64) {
        let w = window.clone();
        on_main(window.app_handle(), move |mtm| {
            let Ok(ptr) = w.ns_window() else { return };
            // SAFETY: Tauri returns its live NSWindow; this is the main thread.
            let Some(source) = (unsafe { ptr.cast::<NSWindow>().as_ref() }) else {
                return;
            };
            let Some(page) = source.contentView() else {
                return;
            };
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                to_rect(frame, main_height(mtm)),
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            );
            // SAFETY: `PANELS` owns the panel, so closing must not free it too.
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setTitle(&source.title());
            panel.setHidesOnDeactivate(false);
            // Stays when the rest of Porridge is hidden.
            panel.setCanHide(false);
            panel.setBecomesKeyOnlyIfNeeded(true);
            panel.setLevel(NSStatusWindowLevel);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            source.setContentView(Some(&NSView::new(mtm)));
            panel.setContentView(Some(&page));
            page.setWantsLayer(true);
            if let Some(layer) = page.layer() {
                layer.setCornerRadius(corner_radius);
                layer.setMasksToBounds(true);
            }
            panel.setHasShadow(true);
            panel.orderFrontRegardless();
            PANELS.with_borrow_mut(|p| p.insert(w.label().to_string(), panel));
        });
    }

    pub fn show<R: Runtime>(app: &AppHandle<R>, label: &str) {
        let label = label.to_string();
        on_main(app, move |_| {
            if let Some(p) = panel(&label) {
                p.orderFrontRegardless();
            }
        });
    }

    pub fn hide<R: Runtime>(app: &AppHandle<R>, label: &str) {
        let label = label.to_string();
        on_main(app, move |_| {
            if let Some(p) = panel(&label) {
                p.orderOut(None);
            }
        });
    }

    /// Closes the panel, and the Tauri window its page came from.
    pub fn close<R: Runtime>(app: &AppHandle<R>, label: &str) {
        let Some(w) = app.get_webview_window(label) else {
            return;
        };
        let source = w.clone();
        on_main(app, move |mtm| {
            let Some(panel) = PANELS.with_borrow_mut(|p| p.remove(source.label())) else {
                return;
            };
            panel.orderOut(None);
            // Give the page back, so Tauri frees it like any other.
            if let (Some(page), Ok(ptr)) = (panel.contentView(), source.ns_window()) {
                panel.setContentView(Some(&NSView::new(mtm)));
                // SAFETY: as in `float`.
                if let Some(source) = unsafe { ptr.cast::<NSWindow>().as_ref() } {
                    source.setContentView(Some(&page));
                }
            }
            panel.close();
        });
        let _ = w.close();
    }

    pub fn frame<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<Frame> {
        let label = label.to_string();
        on_main(app, move |mtm| {
            let f = panel(&label)?.frame();
            Some(Frame {
                x: f.origin.x,
                y: main_height(mtm) - f.origin.y - f.size.height,
                w: f.size.width,
                h: f.size.height,
            })
        })?
    }

    pub fn set_frame<R: Runtime>(app: &AppHandle<R>, label: &str, frame: Frame, slide: bool) {
        let label = label.to_string();
        on_main(app, move |mtm| {
            if let Some(p) = panel(&label) {
                p.setFrame_display_animate(to_rect(frame, main_height(mtm)), true, slide);
                p.invalidateShadow();
            }
        });
    }

    pub fn mouse_down<R: Runtime>(app: &AppHandle<R>) -> bool {
        on_main(app, |_| NSEvent::pressedMouseButtons() & 1 == 1).unwrap_or(false)
    }

    pub fn drag<R: Runtime>(window: &WebviewWindow<R>) {
        let label = window.label().to_string();
        on_main(window.app_handle(), move |_| {
            let Some(p) = panel(&label) else { return };
            // The page's own mouse-down is over by the time this runs, so
            // describe the press again from where the mouse is now.
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDown,
                p.convertPointFromScreen(NSEvent::mouseLocation()),
                NSEventModifierFlags::empty(),
                0.0,
                p.windowNumber(),
                None,
                0,
                1,
                1.0,
            );
            // Released already: nothing to drag.
            if let Some(event) = event
                && NSEvent::pressedMouseButtons() & 1 == 1
            {
                p.performWindowDragWithEvent(&event);
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn converts_to_appkits_upside_down_coordinates() {
            let f = Frame {
                x: 10.0,
                y: 100.0,
                w: 340.0,
                h: 320.0,
            };
            let r = to_rect(f, 900.0);
            assert_eq!((r.origin.x, r.origin.y), (10.0, 480.0));
            assert_eq!((r.size.width, r.size.height), (340.0, 320.0));
        }
    }
}

/// Elsewhere an ordinary always-on-top window does.
#[cfg(not(target_os = "macos"))]
mod plain {
    use super::*;
    use tauri::{LogicalPosition, LogicalSize};

    pub fn float<R: Runtime>(window: &WebviewWindow<R>, _: Frame, _: f64) {
        let _ = window.show();
    }
    pub fn show<R: Runtime>(app: &AppHandle<R>, label: &str) {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.show();
        }
    }
    pub fn hide<R: Runtime>(app: &AppHandle<R>, label: &str) {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.hide();
        }
    }
    pub fn close<R: Runtime>(app: &AppHandle<R>, label: &str) {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.close();
        }
    }
    pub fn frame<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<Frame> {
        let w = app.get_webview_window(label)?;
        let scale = w.scale_factor().ok()?;
        let p = w.outer_position().ok()?.to_logical::<f64>(scale);
        let s = w.outer_size().ok()?.to_logical::<f64>(scale);
        Some(Frame {
            x: p.x,
            y: p.y,
            w: s.width,
            h: s.height,
        })
    }
    pub fn set_frame<R: Runtime>(app: &AppHandle<R>, label: &str, f: Frame, _: bool) {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.set_size(LogicalSize::new(f.w, f.h));
            let _ = w.set_position(LogicalPosition::new(f.x, f.y));
        }
    }
    pub fn mouse_down<R: Runtime>(_: &AppHandle<R>) -> bool {
        false
    }
    pub fn drag<R: Runtime>(window: &WebviewWindow<R>) {
        let _ = window.start_dragging();
    }
}
