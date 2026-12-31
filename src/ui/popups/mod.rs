pub mod app_icon;
pub mod calendar;
pub mod cheatsheet;
pub mod clipboard;
pub(crate) mod common;
pub mod control;
pub mod hover_preview;
mod lifecycle;
#[cfg(test)]
pub(crate) use lifecycle::select_prev_foreground;
pub mod media;
pub mod notes;
pub mod overview;
pub mod palette;
mod palette_switcher;
#[cfg(test)]
pub(crate) use palette_switcher::palette_action_restores_focus;
pub use palette_switcher::{next_switcher_index, next_switcher_index_ext};
pub mod settings;
pub mod switcher;
pub mod system;
pub mod thumb;
pub mod wallpapers;
