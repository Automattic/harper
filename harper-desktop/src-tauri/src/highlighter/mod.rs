mod error;
mod fonts;
mod render_state;
mod window;
mod window_manager;

pub use error::Error;
use window_manager::WindowManager;
pub use window_manager::WindowManagerCallbacks as HighlighterCallbacks;

use harper_core::{Document, linting::Lint};

use crate::os_broker::OsBroker;
use crate::rect::ActionableLint;

type IgnoreLint = Box<dyn FnMut(&Lint, &Document)>;
type AddToDictionary = Box<dyn FnMut(&str)>;
type DisableRule = Box<dyn FnMut(&str)>;
type RefreshConfig = Box<dyn FnMut()>;
type OpenSettings = Box<dyn FnMut()>;
type OnSuggestionApplied = Box<dyn FnMut(&str)>;

/// Public entry point for the screen highlighter system.
///
/// `Highlighter` delegates native window/event-loop work to the window manager. Keeping this as the
/// top-level type gives future callers one place to configure or update highlighter state without
/// depending on the windowing implementation.
pub struct Highlighter {
    window_manager: WindowManager,
}

impl Highlighter {
    pub fn new(
        os_broker: impl OsBroker + 'static,
        callbacks: HighlighterCallbacks,
    ) -> Result<Self, Error> {
        Ok(Self {
            window_manager: WindowManager::new(Box::new(os_broker), callbacks)?,
        })
    }

    pub fn run_window_for_each_monitor(self) -> Result<(), Error> {
        self.window_manager.run_window_for_each_monitor()
    }

    pub fn set_rects(&mut self, rects: Vec<ActionableLint>) {
        self.window_manager.set_rects(rects);
    }
}
