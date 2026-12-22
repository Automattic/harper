use cached::cached;
mod accessibility_activation;
mod accessibility_text;
mod app_catalog;
mod app_icons;
mod core_foundation_utilities;
mod focused_target;
mod focused_window_pid;
mod screenshot;
mod text_handler;
mod window_stability;

use accessibility::TreeWalker;
use accessibility::ui_element::AXUIElement;
use accessibility_sys::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXFocusedUIElementAttribute,
    kAXTrustedCheckOptionPrompt,
};
use accessibility_sys::{error_string, pid_t};
use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use harper_core::linting::Lint;
use objc2_app_kit::NSRunningApplication;
use send_wrapper::SendWrapper;
use std::process::Command;
use std::time::Duration;
use std::{
    collections::{BTreeMap, HashMap},
    error::Error as StdError,
    sync::Mutex,
    time::Instant,
};

use crate::os_broker::{AccessibilityPermissionStatus, AppSearchResult, LintText, OsBroker};
use crate::rect::ActionableLint;

use self::accessibility_activation::{
    ACCESSIBILITY_ACTIVATION_RETRY_INTERVAL, AccessibilityActivationState,
    AccessibilityActivationStatus, AccessibilityActivationVerification,
    accessibility_activation_verification_retry_interval,
    is_unsupported_accessibility_activation_error, release_accessibility_activation,
    set_enhanced_user_interface_preserving_previous, verify_accessibility_activation,
};
use self::accessibility_text::RectCollector;
use self::core_foundation_utilities::ax_element_attribute;
use self::focused_target::FocusedTarget;
use self::screenshot::ScreenshotPoll;
use self::window_stability::{
    WINDOW_MOVEMENT_SETTLE_DURATION, WindowMovementState, frontmost_window_frame_for_pid,
    settled_window_state, window_frame_changed,
};

/// Must match `identifier` in `tauri.conf.json`.
const BUNDLE_ID: &str = "com.elijahpotter.harper-desktop";

/// macOS implementation of the OS data the highlighter needs.
///
/// `MacBroker` owns focus memory because clicking the overlay can make the highlighter process the
/// focused application. Remembering the last non-highlighter PID and exact UI element lets
/// accessibility reads continue targeting the field the user was reviewing.
pub struct MacBroker {
    /// Tauri requires a Send broker; retained AX handles must stay on their capturing thread.
    /// The wrapper enforces that restriction for access and drop. Only the highlighter populates it.
    last_focused: Option<SendWrapper<FocusedTarget>>,
    is_integration_enabled: Box<dyn FnMut(&str) -> bool + Send + Sync>,
    application_icon_cache: Mutex<HashMap<String, Vec<u8>>>,
    text_handler: std::sync::Arc<text_handler::RoutingTextHandler>,
    mail_geometry: text_handler::MailGeometryCache,
    mail_linter: Option<SendWrapper<LintText>>,
    edit_error: Option<String>,
    window_movement: Option<WindowMovementState>,
    accessibility_activation: Option<AccessibilityActivationState>,
    screenshot_poll: ScreenshotPoll,
}

impl MacBroker {
    /// Creates a broker with an app policy that may register newly encountered bundle IDs.
    /// The policy is called before reading the app's text and may change as settings are refreshed.
    pub fn new(is_integration_enabled: impl FnMut(&str) -> bool + Send + Sync + 'static) -> Self {
        Self {
            last_focused: None,
            is_integration_enabled: Box::new(is_integration_enabled),
            application_icon_cache: Mutex::new(HashMap::new()),
            text_handler: Default::default(),
            mail_geometry: Default::default(),
            mail_linter: None,
            edit_error: None,
            window_movement: None,
            accessibility_activation: None,
            screenshot_poll: ScreenshotPoll::new(Instant::now()),
        }
    }

    /// Installs a highlighter-thread callback that checks the exact Mail snapshot.
    /// The shared debounce can return results for a previous snapshot.
    pub fn with_mail_linter(
        mut self,
        lint: impl FnMut(&str) -> BTreeMap<String, Vec<Lint>> + 'static,
    ) -> Self {
        self.mail_linter = Some(SendWrapper::new(Box::new(lint)));
        self
    }

    /// Refreshes the exact target during external focus and preserves it during overlay focus.
    ///
    /// The element lookup runs on every external-focus read, even within the same application.
    /// A failed lookup clears the remembered element; it must not silently retain a different field.
    fn resolve_target(
        &mut self,
        focused_pid: pid_t,
        read_element: impl FnOnce(pid_t) -> Option<AXUIElement>,
    ) -> Option<FocusedTarget> {
        if focused_pid != std::process::id() as pid_t {
            self.last_focused = Some(SendWrapper::new(FocusedTarget {
                pid: focused_pid,
                element: read_element(focused_pid),
            }));
        }

        self.last_focused.as_deref().cloned()
    }

    /// Check if the frontmost window for a given process is currently moving.
    fn window_is_moving(&mut self, pid: pid_t) -> bool {
        let Some(frame) = frontmost_window_frame_for_pid(pid) else {
            self.window_movement = None;
            return true;
        };

        let now = Instant::now();
        let Some(state) = &mut self.window_movement else {
            self.window_movement = Some(settled_window_state(pid, frame, now));
            return false;
        };

        if state.pid != pid {
            *state = settled_window_state(pid, frame, now);
            return false;
        }

        if window_frame_changed(state.frame, frame) {
            state.frame = frame;
            state.last_changed_at = now;
            return true;
        }

        now.duration_since(state.last_changed_at) < WINDOW_MOVEMENT_SETTLE_DURATION
    }

    /// Clears activation state and restores any saved AX attribute value.
    fn reset_accessibility_activation(&mut self) {
        if let Some(state) = self.accessibility_activation.take() {
            release_accessibility_activation(&state);
        }
    }

    /// Activates the focused app and waits until text range bounds are usable.
    fn ensure_accessibility_activation(
        &mut self,
        pid: pid_t,
        bundle_id: &str,
        app: &AXUIElement,
    ) -> bool {
        let needs_new_activation = match &self.accessibility_activation {
            Some(state) => state.pid != pid || state.bundle_id != bundle_id,
            None => true,
        };

        if needs_new_activation {
            self.reset_accessibility_activation();
            return self.request_enhanced_user_interface(pid, bundle_id, app);
        }

        let Some(status) = self
            .accessibility_activation
            .as_ref()
            .map(|state| state.status)
        else {
            return self.request_enhanced_user_interface(pid, bundle_id, app);
        };

        let now = Instant::now();
        match status {
            AccessibilityActivationStatus::Ready => true,
            AccessibilityActivationStatus::Pending {
                ready_at,
                verification_attempts,
            } => {
                if now < ready_at {
                    return false;
                }

                let verification = verify_accessibility_activation(app);

                if verification == AccessibilityActivationVerification::FoundTextRangeBounds {
                    eprintln!(
                        "Accessibility activation verified for {bundle_id} pid {pid}: {verification:?}"
                    );
                    if let Some(state) = &mut self.accessibility_activation {
                        state.status = AccessibilityActivationStatus::Ready;
                    }
                    return true;
                }

                let next_verification_attempts = verification_attempts.saturating_add(1);
                let retry_interval = accessibility_activation_verification_retry_interval(
                    next_verification_attempts,
                );

                eprintln!(
                    "Accessibility activation for {bundle_id} pid {pid} is not ready for text metrics yet: {verification:?}; retrying verification in {} ms",
                    retry_interval.as_millis()
                );
                if let Some(state) = &mut self.accessibility_activation {
                    state.status = AccessibilityActivationStatus::Pending {
                        ready_at: instant_after(now, retry_interval),
                        verification_attempts: next_verification_attempts,
                    };
                }

                false
            }
            AccessibilityActivationStatus::RetryLater => {
                let Some(last_attempted_at) = self
                    .accessibility_activation
                    .as_ref()
                    .map(|state| state.last_attempted_at)
                else {
                    return self.request_enhanced_user_interface(pid, bundle_id, app);
                };

                if now.duration_since(last_attempted_at) < ACCESSIBILITY_ACTIVATION_RETRY_INTERVAL {
                    return false;
                }

                self.reset_accessibility_activation();
                self.request_enhanced_user_interface(pid, bundle_id, app)
            }
        }
    }

    /// Requests `AXEnhancedUserInterface`, preserving the previous value if readable.
    fn request_enhanced_user_interface(
        &mut self,
        pid: pid_t,
        bundle_id: &str,
        app: &AXUIElement,
    ) -> bool {
        let now = Instant::now();
        let settle_duration = accessibility_activation::CHROMIUM_ACCESSIBILITY_SETTLE_DURATION;

        match set_enhanced_user_interface_preserving_previous(app, true) {
            Ok(enhanced_user_interface_restore_value) => {
                eprintln!(
                    "Requested AXEnhancedUserInterface for {bundle_id} pid {pid}; waiting for Chromium debounce"
                );
                self.accessibility_activation = Some(AccessibilityActivationState {
                    pid,
                    bundle_id: bundle_id.to_string(),
                    status: AccessibilityActivationStatus::Pending {
                        ready_at: instant_after(now, settle_duration),
                        verification_attempts: 0,
                    },
                    last_attempted_at: now,
                    enhanced_user_interface_restore_value,
                });
                false
            }
            Err(error) if is_unsupported_accessibility_activation_error(error) => {
                eprintln!(
                    "AXEnhancedUserInterface unsupported for {bundle_id} pid {pid}: {}; proceeding to verification",
                    error_string(error)
                );
                self.accessibility_activation = Some(AccessibilityActivationState {
                    pid,
                    bundle_id: bundle_id.to_string(),
                    status: AccessibilityActivationStatus::Pending {
                        ready_at: now,
                        verification_attempts: 0,
                    },
                    last_attempted_at: now,
                    enhanced_user_interface_restore_value: None,
                });
                false
            }
            Err(error) => {
                eprintln!(
                    "Unable to request AXEnhancedUserInterface for {bundle_id} pid {pid}: {}",
                    error_string(error)
                );
                self.accessibility_activation = Some(AccessibilityActivationState {
                    pid,
                    bundle_id: bundle_id.to_string(),
                    status: AccessibilityActivationStatus::RetryLater,
                    last_attempted_at: now,
                    enhanced_user_interface_restore_value: None,
                });
                false
            }
        }
    }
}

impl Drop for MacBroker {
    fn drop(&mut self) {
        self.reset_accessibility_activation();
    }
}

pub type LintCallback<'a> = dyn FnMut(&str) -> BTreeMap<String, Vec<Lint>> + 'a;

impl OsBroker for MacBroker {
    fn is_harper_desktop(app_id: &str) -> bool {
        app_id == BUNDLE_ID
    }

    fn should_hide_overlay(&mut self) -> bool {
        self.screenshot_poll.is_running()
    }

    fn get_boxes(&mut self, lint_text: &mut LintCallback) -> Option<Vec<ActionableLint>> {
        if let Some(Err(error)) = text_handler::MailTextHandler::poll_edit() {
            eprintln!("Unable to apply Mail suggestion: {error}");
            self.edit_error = Some(error);
        }
        if text_handler::MailTextHandler::edit_pending() {
            return None;
        }
        let focused_pid = match focused_window_pid::focused_window_pid() {
            Ok(pid) => pid,
            Err(err) => {
                self.window_movement = None;
                self.reset_accessibility_activation();
                eprintln!("Unable to identify focused window: {err}");
                return self.mail_geometry.clear().then(Vec::new);
            }
        };
        let Some(target) = self.resolve_target(focused_pid, |pid| {
            ax_element_attribute(&AXUIElement::application(pid), kAXFocusedUIElementAttribute).ok()
        }) else {
            self.mail_geometry.clear();
            self.window_movement = None;
            self.reset_accessibility_activation();
            return Some(Vec::new());
        };
        let pid = target.pid;

        let bundle_identifier = match bundle_identifier_for_pid(pid) {
            Ok(Some(bundle_identifier)) => bundle_identifier,
            Ok(None) => {
                self.window_movement = None;
                self.reset_accessibility_activation();
                return self.mail_geometry.clear().then(Vec::new);
            }
            Err(error) => {
                self.window_movement = None;
                self.reset_accessibility_activation();
                eprintln!("Unable to identify focused app bundle: {error}");
                return self.mail_geometry.clear().then(Vec::new);
            }
        };

        if !(self.is_integration_enabled)(&bundle_identifier) {
            self.mail_geometry = Default::default();
            self.window_movement = None;
            self.reset_accessibility_activation();
            return Some(Vec::new());
        }

        // Hide highlights while window is moving to avoid "sliding" behavior.
        if self.window_is_moving(pid) {
            return Some(Vec::new());
        }

        // Mail's generic activation probe and application fallback can read received
        // messages. Its handler only visits the captured composition window.
        if bundle_identifier == text_handler::MailTextHandler::BUNDLE_ID {
            self.reset_accessibility_activation();
            let Some(lint_mail) = self.mail_linter.as_deref_mut() else {
                return Some(Vec::new());
            };
            return Some(text_handler::MailTextHandler::collect_lints(
                pid,
                target.element.as_ref(),
                &mut self.mail_geometry,
                lint_mail.as_mut(),
            ));
        }
        if self.mail_geometry.clear() {
            return Some(Vec::new());
        }

        let el = AXUIElement::application(pid);
        if !self.ensure_accessibility_activation(pid, &bundle_identifier, &el) {
            return None;
        }

        let Some(focused) = target.traversal_root(focused_pid == std::process::id() as pid_t)
        else {
            return Some(Vec::new());
        };

        let walker = TreeWalker::new();
        let collector = RectCollector::new(
            lint_text,
            pid,
            bundle_identifier.into(),
            self.text_handler.clone(),
        );

        walker.walk(&focused, &collector);

        collector.unwrap_rects()
    }

    fn take_edit_error(&mut self) -> Option<String> {
        self.edit_error.take()
    }

    fn cursor_position(&self) -> Option<egui::Pos2> {
        let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
        let event = CGEvent::new(source).ok()?;
        let location = event.location();

        Some(egui::pos2(location.x as f32, location.y as f32))
    }

    fn accessibility_permission_status(&self) -> AccessibilityPermissionStatus {
        if unsafe { AXIsProcessTrusted() } {
            AccessibilityPermissionStatus::Granted
        } else {
            AccessibilityPermissionStatus::NotGranted
        }
    }

    fn request_accessibility_permission(&self) -> AccessibilityPermissionStatus {
        let prompt_key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let prompt_value = CFBoolean::true_value();
        let options: CFDictionary<CFString, CFBoolean> =
            CFDictionary::from_CFType_pairs(&[(prompt_key, prompt_value)]);

        if unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) } {
            AccessibilityPermissionStatus::Granted
        } else {
            AccessibilityPermissionStatus::NotGranted
        }
    }

    fn integration_display_name(&self, bundle_id: &str) -> String {
        app_catalog::integration_display_name(bundle_id)
    }

    fn installed_application_bundle_ids(&self) -> Result<Vec<String>, String> {
        let ids = app_catalog::installed_application_bundle_ids()?;
        Ok(ids.iter().cloned().collect())
    }

    fn application_icon_png(&self, bundle_id: &str) -> Result<Vec<u8>, String> {
        let bundle_id = bundle_id.trim();

        if bundle_id.is_empty() {
            return Err("Bundle ID cannot be empty.".to_string());
        }

        if let Some(icon_png) = self
            .application_icon_cache
            .lock()
            .map_err(|error| format!("Failed to read application icon cache: {error}"))?
            .get(bundle_id)
            .cloned()
        {
            return Ok(icon_png);
        }

        let icon_png = app_icons::application_icon_png(bundle_id)?;
        self.application_icon_cache
            .lock()
            .map_err(|error| format!("Failed to update application icon cache: {error}"))?
            .insert(bundle_id.to_string(), icon_png.clone());

        Ok(icon_png)
    }

    fn launch_app_bundle(&self, bundle_id: &str) -> Result<(), String> {
        let bundle_id: &str = bundle_id;
        let bundle_id = bundle_id.trim();
        if bundle_id.is_empty() {
            return Err("Bundle ID cannot be empty.".to_string());
        }
        Command::new("open")
            .arg("-b")
            .arg(bundle_id)
            .spawn()
            .map_err(|error| format!("Failed to launch {bundle_id}: {error}"))?;
        Ok(())
    }

    fn search_apps(&self, query: &str) -> Result<Vec<AppSearchResult>, String> {
        let list = app_catalog::installed_application_search_results()?;

        let query = query.trim();

        if query.is_empty() {
            return Ok(list.to_vec());
        }

        if let Some(result) = list
            .iter()
            .find(|result| result.bundle_id == query)
            .cloned()
        {
            return Ok(vec![result]);
        }

        let lower_query = query.to_lowercase();
        Ok(list
            .iter()
            .filter(|result| {
                result.name.to_lowercase().contains(&lower_query)
                    || result.bundle_id.to_lowercase().contains(&lower_query)
            })
            .cloned()
            .collect())
    }
}

#[cached(max_size = 1_000)]
fn bundle_identifier_for_pid(pid: pid_t) -> Result<Option<String>, Box<dyn StdError>> {
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return Ok(None);
    };
    let Some(bundle_identifier) = app.bundleIdentifier() else {
        return Ok(None);
    };

    Ok(Some(bundle_identifier.to_string()))
}

/// Adds a duration to an instant without panicking on overflow.
fn instant_after(now: Instant, duration: Duration) -> Instant {
    now.checked_add(duration).unwrap_or(now)
}
