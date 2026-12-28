//! OS integration that does not depend on the UI toolkit.
//!
//! * [`hotkeys`] — system-wide keyboard shortcuts
//! * [`selection`] — "what text does the user currently have selected?"
//! * [`ipc`] — single-instance handling and remote control from the CLI
//! * [`window`] — placing the control panel: on top, on every desktop, out of the way
//! * [`console`] — command line output for a windowed Windows program

pub mod console;
pub mod hotkeys;
pub mod ipc;
#[cfg(all(unix, not(target_os = "macos")))]
mod kwin;
pub mod selection;
pub mod window;
