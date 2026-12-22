use harper_core::linting::Lint;
use serde::Serialize;
use std::collections::BTreeMap;

use crate::rect::ActionableLint;

pub type LintText = Box<dyn FnMut(&str) -> BTreeMap<String, Vec<Lint>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AccessibilityPermissionStatus {
    Granted,
    NotGranted,
    Unsupported,
}

/// Provides platform-specific state needed by the highlighter without coupling rendering to an OS.
///
/// The highlighter needs both accessibility-derived lint rectangles and global cursor position, but
/// those APIs are platform-specific. This trait keeps the event loop and renderer independent from
/// macOS accessibility and pointer APIs.
pub trait OsBroker {
    /// Identifies Harper for automatic-discovery exclusion, not for manual integration policy.
    ///
    /// Uses the configured bundle ID on macOS and the current executable path on Windows.
    /// Unsupported platforms return `false`. No broker instance is needed; `Self: Sized` keeps
    /// the trait usable as `dyn OsBroker`.
    fn is_harper_desktop(_app_id: &str) -> bool
    where
        Self: Sized,
    {
        false
    }

    /// Get the actionable lint boxes from the OS, provided a linting source.
    ///
    /// `None` means the accessibility read failed and the last successful result should be retained.
    fn get_boxes(
        &mut self,
        lint_text: &mut dyn FnMut(&str) -> BTreeMap<String, Vec<Lint>>,
    ) -> Option<Vec<ActionableLint>>;

    /// Take a failed suggestion's message for display without exposing source text.
    fn take_edit_error(&mut self) -> Option<String> {
        None
    }

    /// Grab the position of the user's cursor on the screen.
    fn cursor_position(&self) -> Option<egui::Pos2>;

    /// Whether the OS currently requires the overlay to be hidden.
    /// Implementations may cache platform checks between calls.
    fn should_hide_overlay(&mut self) -> bool;

    /// Check whether Harper has permission to access the OS' native accessibility API.
    fn accessibility_permission_status(&self) -> AccessibilityPermissionStatus;

    /// Request permission to access the OS' native accessibility API.
    fn request_accessibility_permission(&self) -> AccessibilityPermissionStatus;

    /// Given an application identifier, find that integration's human-readable name.
    fn integration_display_name(&self, bundle_id: &str) -> String {
        bundle_id.to_owned()
    }

    /// Returns the bundle identifiers for installed graphical applications.
    ///
    /// Implementations should return stable bundle ID strings, sorted and deduplicated where
    /// possible. Platforms that do not support bundle IDs should return an error.
    fn installed_application_bundle_ids(&self) -> Result<Vec<String>, String>;

    /// Returns the application icon for `bundle_id` encoded as PNG bytes.
    ///
    /// The broker returns raw bytes so callers can choose their own transport format, such as a
    /// Tauri command converting them into a data URL.
    fn application_icon_png(&self, _bundle_id: &str) -> Result<Vec<u8>, String>;

    /// Start an application given its bundle ID.
    fn launch_app_bundle(&self, _bundle_id: &str) -> Result<(), String>;

    /// Search for an application in the OS' global list of installed apps.
    fn search_apps(&self, _query: &str) -> Result<Vec<AppSearchResult>, String>;
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSearchResult {
    pub name: String,
    pub bundle_id: String,
}

/// No-op platform broker for targets that do not have an OS implementation yet.
///
/// This lets the highlighter compile on non-macOS platforms while making it explicit that there is
/// currently no accessibility or cursor integration there.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[derive(Default)]
pub struct NoopBroker;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl OsBroker for NoopBroker {
    fn should_hide_overlay(&mut self) -> bool {
        false
    }

    fn get_boxes(
        &mut self,
        _lint_text: &mut dyn FnMut(&str) -> BTreeMap<String, Vec<Lint>>,
    ) -> Option<Vec<ActionableLint>> {
        Some(Vec::new())
    }

    fn cursor_position(&self) -> Option<egui::Pos2> {
        None
    }

    fn accessibility_permission_status(&self) -> AccessibilityPermissionStatus {
        AccessibilityPermissionStatus::Unsupported
    }

    fn request_accessibility_permission(&self) -> AccessibilityPermissionStatus {
        AccessibilityPermissionStatus::Unsupported
    }

    fn installed_application_bundle_ids(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn application_icon_png(&self, _bundle_id: &str) -> Result<Vec<u8>, String> {
        Err("Cannot get application icons.".to_string())
    }

    fn launch_app_bundle(&self, _bundle_id: &str) -> Result<(), String> {
        Ok(())
    }

    fn search_apps(&self, _query: &str) -> Result<Vec<AppSearchResult>, String> {
        Ok(Vec::new())
    }
}
