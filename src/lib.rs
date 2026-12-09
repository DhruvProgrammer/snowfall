//! Snowfall - a cozy seasonal weather overlay for Windows.
//!
//! The crate is split into a pure, Win32-free core ([`sim`], [`render`],
//! [`settings`], [`logging`]) and a thin platform shell in `main.rs`
//! (overlay windows, tray icon, input, power policy). Keeping the simulation
//! free of Win32 calls is what makes it fully unit-testable headlessly.

pub mod logging;
pub mod render;
pub mod settings;
pub mod sim;
