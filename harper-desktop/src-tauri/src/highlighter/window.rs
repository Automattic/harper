use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use egui_wgpu::wgpu::PresentMode;
use egui_wgpu::winit::Painter;
use egui_wgpu::{RendererOptions, WgpuConfiguration, WgpuSetup};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{Window as WinitWindow, WindowButtons, WindowId, WindowLevel};

use super::Error;
use super::render_state::RenderState;

/// A transparent click-through overlay window for one monitor.
///
/// `Window` owns the native winit window plus egui/wgpu integration required to render into it. It
/// deliberately does not own highlighter drawing decisions; those are supplied by `RenderState`
/// during each redraw.
///
/// Each window owns its own egui context. A painter only receives the texture updates (such as
/// font atlas changes) from passes run on its own window, so windows that share one context end
/// up drawing with incomplete textures.
pub struct Window {
    inner: Arc<WinitWindow>,
    egui_state: egui_winit::State,
    painter: Painter,
    viewport_id: egui::ViewportId,
}

impl Window {
    pub async fn new(
        event_loop: &ActiveEventLoop,
        monitor: MonitorHandle,
        visible: bool,
    ) -> Result<Self, Error> {
        let context = super::fonts::context();
        let position = monitor.position();
        let size = monitor.size();
        let attributes = WinitWindow::default_attributes()
            .with_title("Harper")
            .with_inner_size(size)
            .with_position(position)
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::empty())
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_visible(visible)
            .with_active(false);

        // DWM blur-behind alone leaves the Win32 redirection surface opaque white, hiding the
        // transparent wgpu swapchain. Skipping the redirection bitmap lets its alpha composite.
        #[cfg(target_os = "windows")]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_no_redirection_bitmap(true)
        };

        // Deliver the first click on an inactive non-activating overlay panel directly to egui.
        #[cfg(target_os = "macos")]
        let attributes = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attributes.with_accepts_first_mouse(true)
        };

        let window = Arc::new(event_loop.create_window(attributes)?);

        #[cfg(target_os = "macos")]
        macos_panel::configure_non_activating_panel(&window);

        window.set_outer_position(PhysicalPosition::new(position.x, position.y));
        let _ = window.request_inner_size(PhysicalSize::new(size.width, size.height));
        window.set_cursor_hittest(false)?;
        let viewport_id = egui::ViewportId::from_hash_of(window.id());

        let egui_state = egui_winit::State::new(
            context.clone(),
            viewport_id,
            event_loop,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );

        let mut painter = Painter::new(
            context,
            WgpuConfiguration {
                present_mode: PresentMode::Fifo,
                wgpu_setup: WgpuSetup::from_display_handle(event_loop.owned_display_handle()),
                ..Default::default()
            },
            true,
            RendererOptions::default(),
        )
        .await;
        painter
            .set_window(viewport_id, Some(window.clone()))
            .await?;
        window.request_redraw();

        Ok(Self {
            inner: window,
            egui_state,
            painter,
            viewport_id,
        })
    }

    pub fn id(&self) -> WindowId {
        self.inner.id()
    }

    pub fn request_redraw(&self) {
        self.inner.request_redraw();
    }

    /// Restore overlays without making them key or interrupting typing in the underlying app.
    #[cfg(target_os = "macos")]
    pub fn set_visible(&self, visible: bool) {
        use objc2_app_kit::NSView;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let handle = self.inner.window_handle().expect("overlay window handle");
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            unreachable!("macOS overlay must have an AppKit window handle");
        };
        // SAFETY: Winit owns this live NSView, and overlay lifecycle operations run on the main
        // event-loop thread. Keep the window handle alive while accessing the view and its window.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let window = view.window().expect("overlay view must belong to a window");
        if visible {
            window.orderFrontRegardless();
        } else {
            window.orderOut(None);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub fn set_visible(&self, visible: bool) {
        self.inner.set_visible(visible);
    }

    /// Controls whether the transparent overlay can receive pointer events.
    ///
    /// Highlight windows are click-through by default so the underlying app remains usable. The
    /// window manager temporarily enables hit-testing when global cursor polling shows the pointer
    /// is over an interactive highlight or popup.
    pub fn set_cursor_hittest(&self, enabled: bool) -> Result<(), Error> {
        self.inner.set_cursor_hittest(enabled)?;

        Ok(())
    }

    pub fn handle_event(&mut self, event: &WindowEvent) {
        let response = self.egui_state.on_window_event(&self.inner, event);

        // RedrawRequested is already being serviced. Egui marks it as repaint-worthy too;
        // forwarding that response would perpetually submit frames even with no UI changes.
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            self.inner.request_redraw();
        }

        if let WindowEvent::Resized(size) = event
            && let (Some(width), Some(height)) =
                (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        {
            self.painter
                .on_window_resized(self.viewport_id, width, height);
            self.inner.request_redraw();
        }
    }

    /// The window's bounds in the screen coordinates that lints and the cursor use.
    ///
    /// On platforms that cannot report where the window is, this assumes the window is at the
    /// screen's origin.
    pub fn screen_rect(&self) -> egui::Rect {
        let pixels_per_point =
            egui_winit::pixels_per_point(self.egui_state.egui_ctx(), &self.inner);

        egui_winit::inner_rect_in_points(&self.inner, pixels_per_point).unwrap_or_else(|| {
            let size = self.inner.inner_size();
            egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size.width as f32, size.height as f32) / pixels_per_point,
            )
        })
    }

    /// Draws `render_state` into this window, which is `screen_rects[index]`.
    ///
    /// Returns egui's next repaint delay for this viewport. `Duration::MAX` means there is no
    /// scheduled repaint; input and OS invalidation can still request a frame independently.
    pub fn render(
        &mut self,
        render_state: &mut RenderState,
        screen_rects: &[egui::Rect],
        index: usize,
    ) -> Duration {
        let context = self.egui_state.egui_ctx().clone();
        let input = self.egui_state.take_egui_input(&self.inner);
        let output = context.run_ui(input, |ui| {
            render_state.render(ui, screen_rects, index);
        });

        let repaint_delay = output
            .viewport_output
            .get(&self.viewport_id)
            .map_or(Duration::MAX, |viewport| viewport.repaint_delay);

        self.egui_state
            .handle_platform_output(&self.inner, output.platform_output);

        let clipped_primitives = context.tessellate(output.shapes, output.pixels_per_point);
        self.painter.paint_and_update_textures(
            self.viewport_id,
            output.pixels_per_point,
            [0.0, 0.0, 0.0, 0.0],
            &clipped_primitives,
            &output.textures_delta,
            Vec::new(),
        );

        repaint_delay
    }
}

#[cfg(target_os = "macos")]
mod macos_panel {
    use std::ptr;

    use objc2::runtime::AnyObject;
    use objc2::{AnyThread, ClassType, MainThreadOnly, define_class};
    use objc2_app_kit::{
        NSPanel, NSResponder, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow,
        NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSKeyValueObservingOptions, NSObject, NSObjectNSKeyValueObserverRegistration, NSRect,
        ns_string,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window as WinitWindow;

    define_class!(
        // SAFETY:
        // - `NSPanel` has no additional subclassing requirements beyond `NSWindow` and adds no
        //   ivars on macOS (verified at runtime before isa-swizzling).
        // - `HarperOverlayPanel` adds no ivars and does not implement `Drop`.
        #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "HarperOverlayPanel"]
        struct HarperOverlayPanel;

        impl HarperOverlayPanel {
            #[unsafe(method(canBecomeKeyWindow))]
            fn can_become_key_window(&self) -> bool {
                false
            }

            #[unsafe(method(canBecomeMainWindow))]
            fn can_become_main_window(&self) -> bool {
                false
            }
        }
    );

    /// Converts a winit-created `NSWindow` into a non-activating `NSPanel` and installs an
    /// `NSTrackingArea` so hover and tooltips still work while the overlay never steals focus.
    pub fn configure_non_activating_panel(window: &WinitWindow) {
        let handle = match window.window_handle() {
            Ok(handle) => handle,
            Err(error) => {
                eprintln!("Skipping non-activating NSPanel promotion: {error}");
                return;
            }
        };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return;
        };

        // SAFETY: Winit owns this live `NSView` on the main thread while `window` is alive.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        install_always_active_tracking_area(view);

        let Some(ns_window) = view.window() else {
            eprintln!("Skipping non-activating NSPanel promotion: overlay view has no window");
            return;
        };
        promote_window_to_non_activating_panel(&ns_window);
    }

    /// AppKit's `NSWindow::setAcceptsMouseMovedEvents(true)` only delivers `mouseMoved:` to the
    /// key window. Adding an `ActiveAlways` tracking area routes `mouseMoved:` to `WinitView`
    /// even when the non-activating overlay panel is never key.
    fn install_always_active_tracking_area(view: &NSView) {
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view;
        // SAFETY: `view` is a live `NSView` on the main thread; `owner` is `view` itself so
        // AppKit sends `mouseMoved:` to `WinitView` while the tracking area is attached to it.
        let tracking_area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        view.addTrackingArea(&tracking_area);
    }

    /// Promotes a `WinitWindow` (`NSWindow` subclass) to `HarperOverlayPanel` (`NSPanel` subclass)
    /// so AppKit honors `NSWindowStyleMask::NonactivatingPanel`.
    ///
    /// Winit registers a KVO observer on `effectiveAppearance` inside `WindowDelegate::new`, which
    /// dynamically swizzles the window's isa to `NSKVONotifying_WinitWindow`. Swizzling directly
    /// over a KVO subclass would cause `WindowDelegate::drop`'s `removeObserver:forKeyPath:` to
    /// throw `NSRangeException`, so we detach and re-attach that observer around `set_class`.
    ///
    /// Coupled to `winit 0.30.13`'s `WindowDelegate` internals; when upgrading `winit`, re-verify
    /// clean quit (`WindowDelegate::drop`) and Light/Dark appearance toggling.
    fn promote_window_to_non_activating_panel(ns_window: &NSWindow) {
        let obj: &AnyObject = ns_window;
        let current_class = obj.class();
        let panel_class = HarperOverlayPanel::class();
        if current_class.instance_size() != panel_class.instance_size() {
            eprintln!(
                "Skipping non-activating NSPanel promotion: instance size mismatch ({} != {})",
                current_class.instance_size(),
                panel_class.instance_size()
            );
            return;
        }

        let kvo_active = current_class
            .name()
            .to_bytes()
            .starts_with(b"NSKVONotifying_");
        let delegate = if kvo_active {
            ns_window.delegate()
        } else {
            None
        };
        let appearance_key = ns_string!("effectiveAppearance");

        if let Some(delegate) = delegate.as_deref() {
            // SAFETY: `winit`'s `WindowDelegate` inherits from `NSObject` and registered itself as
            // the `effectiveAppearance` observer in `WindowDelegate::new`.
            let observer = unsafe { &*(delegate as *const _ as *const NSObject) };
            unsafe {
                ns_window.removeObserver_forKeyPath(observer, appearance_key);
            }
        }

        // SAFETY: `WinitWindow` and `HarperOverlayPanel` both inherit from `NSWindow` with zero
        // extra ivars and identical runtime instance sizes (checked above).
        unsafe {
            AnyObject::set_class(obj, panel_class);
        }

        if let Some(delegate) = delegate.as_deref() {
            // SAFETY: `winit`'s `WindowDelegate` inherits from `NSObject` and was removed as the
            // `effectiveAppearance` observer above; re-attaching it restores KVO bookkeeping so
            // `WindowDelegate::drop` can unregister cleanly.
            let observer = unsafe { &*(delegate as *const _ as *const NSObject) };
            // SAFETY: `observer` is a valid `NSObject` delegate observing `effectiveAppearance`
            // on `ns_window`; `ptr::null_mut()` matches `winit`'s null observer context.
            unsafe {
                ns_window.addObserver_forKeyPath_options_context(
                    observer,
                    appearance_key,
                    NSKeyValueObservingOptions::New | NSKeyValueObservingOptions::Old,
                    ptr::null_mut(),
                );
            }
        }

        let style = ns_window.styleMask() | NSWindowStyleMask::NonactivatingPanel;
        ns_window.setStyleMask(style);
        ns_window.setHidesOnDeactivate(false);
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );

        // SAFETY: `ns_window` was just swizzled to `HarperOverlayPanel`, a subclass of `NSPanel`.
        let panel = unsafe { &*(ns_window as *const NSWindow as *const NSPanel) };
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setWorksWhenModal(true);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn overlay_panel_matches_nswindow_instance_size() {
            assert_eq!(
                HarperOverlayPanel::class().instance_size(),
                NSWindow::class().instance_size()
            );
            assert_eq!(
                HarperOverlayPanel::class().instance_size(),
                NSPanel::class().instance_size()
            );
        }
    }
}
