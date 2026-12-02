//! Turning core data into the (translated) strings and models the UI shows.
//! Each view keeps its last data on the UI thread so a language change can
//! re-render it without asking the worker again.

pub mod apps;
pub mod cleanup;
pub mod overview;
pub mod profiles;
pub mod startup;
pub mod tweaks;
pub mod undo;
pub mod updates;

use crate::ui::MainWindow;

/// Re-renders every page in the current language.
pub fn rerender_all(ui: &MainWindow) {
    overview::rerender(ui);
    startup::rerender(ui);
    cleanup::rerender(ui);
    undo::rerender(ui);
    tweaks::rerender(ui);
    profiles::rerender(ui);
    apps::rerender(ui);
    updates::rerender(ui);
}
