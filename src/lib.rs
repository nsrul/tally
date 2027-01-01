//! Tally, in Rust, drawn with Coffee. The Swift app stays in `Tally/` until this one replaces it.

mod clock;
mod format;
mod gateway;
mod host;
mod model;
mod prefs;
mod quota;
mod store;
mod ui;

pub use ui::start;
