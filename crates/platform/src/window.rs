//! Where the control panel is: above the other windows, on every virtual
//! desktop, or out of the way while nothing is being read.
//!
//! The UI toolkit has no portable switches for any of this, so this talks to
//! the window system directly:
//!
//! * Windows — `SetWindowPos` and `ShowWindow`; there is no public way to put
//!   a window on every virtual desktop
//! * X11 — window manager hints (EWMH)
//! * macOS — the window's level and Spaces behaviour, set on the `NSWindow`
//! * Wayland — no protocol exists. KDE Plasma can be asked through its
//!   window manager's scripting interface; elsewhere this does nothing, and
//!   the compositor's own window rules have to do

use anyhow::Result;
use raw_window_handle::RawWindowHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Above the normal windows of all applications.
    Above,
    /// Among the other windows.
    Normal,
    /// Behind all other windows.
    Behind,
    /// Not visible (minimised, where there is such a thing).
    Hidden,
}

impl Layer {
    fn is_away(self) -> bool {
        matches!(self, Layer::Behind | Layer::Hidden)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub layer: Layer,
    /// Follow the user from one virtual desktop (Space) to the next.
    pub all_desktops: bool,
}

/// Whether [`Placer`] can do anything in this session.
pub fn is_supported() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return is_kde();
    }
    true
}

/// Whether this is a KDE Plasma session.
pub fn is_kde() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| {
        desktops
            .split(':')
            .any(|desktop| desktop.eq_ignore_ascii_case("KDE"))
    })
}

/// Places one window, and remembers how. Use it on the UI thread.
pub struct Placer {
    /// The window's title, which with the process id identifies it to KWin.
    #[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
    title: &'static str,
    last: Option<Placement>,
    /// Things that were on at some point, and so are ours to switch off.
    /// What was never on is left as the user has set it in the desktop.
    owned: Owned,
    #[cfg(all(unix, not(target_os = "macos")))]
    kwin: Option<crate::kwin::Kwin>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Owned {
    pub layer: bool,
    pub all_desktops: bool,
}

impl Placer {
    pub fn new(title: &'static str) -> Self {
        Self {
            title,
            last: None,
            owned: Owned::default(),
            #[cfg(all(unix, not(target_os = "macos")))]
            kwin: None,
        }
    }

    /// Put the window where `placement` says, without giving it the keyboard
    /// focus. Asking again for the same is fine: some window systems forget.
    pub fn place(&mut self, window: RawWindowHandle, placement: Placement) -> Result<()> {
        let last = self.last.replace(placement);
        self.owned.layer |= placement.layer != Layer::Normal;
        self.owned.all_desktops |= placement.all_desktops;
        // Showing and hiding happen once, when they are due. Repeated, they
        // would undo what the user has done to the window since.
        let moved = last.map_or(Layer::Normal, |l| l.layer) != placement.layer;
        let appears = moved && last.is_some_and(|l| l.layer.is_away());
        let result = match window {
            #[cfg(windows)]
            RawWindowHandle::Win32(handle) => {
                windows_impl::place(handle.hwnd.get(), placement.layer, moved, appears)
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            RawWindowHandle::Xcb(handle) => {
                x11::place(handle.window.get(), placement, self.owned, moved, appears)
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            RawWindowHandle::Xlib(handle) => {
                x11::place(handle.window as u32, placement, self.owned, moved, appears)
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            RawWindowHandle::Wayland(_) => {
                if last != Some(placement) {
                    self.ask_kwin(placement, false);
                }
                Ok(())
            }
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(handle) => {
                macos::place(handle.ns_view.as_ptr(), placement, moved, appears);
                Ok(())
            }
            _ => {
                let _ = (moved, appears);
                Ok(())
            }
        };
        // Switched off once, it is the user's again.
        self.owned.layer = placement.layer != Layer::Normal;
        self.owned.all_desktops = placement.all_desktops;
        result
    }

    /// Bring the window to the user and give it the focus, where the toolkit
    /// cannot: Wayland only lets a window ask for attention.
    pub fn activate(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let placement = self.last.unwrap_or(Placement {
                layer: Layer::Normal,
                all_desktops: false,
            });
            self.ask_kwin(placement, true);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn ask_kwin(&mut self, placement: Placement, activate: bool) {
        if !is_kde() {
            return;
        }
        let script = crate::kwin::script(
            std::process::id(),
            self.title,
            placement,
            self.owned,
            activate,
        );
        self.kwin
            .get_or_insert_with(crate::kwin::Kwin::start)
            .run(script);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{Layer, Placement};
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use std::ffi::c_void;

    /// `NSFloatingWindowLevel`: above the normal windows of every app.
    const FLOATING_LEVEL: isize = 3;
    const NORMAL_LEVEL: isize = 0;
    /// `NSWindowCollectionBehaviorCanJoinAllSpaces`: follow the user from
    /// Space to Space instead of staying behind on the one it was opened on.
    const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
    /// `NSWindowCollectionBehaviorFullScreenAuxiliary`: may sit on top of
    /// another app's full-screen window.
    const FULL_SCREEN_AUXILIARY: usize = 1 << 8;

    /// Must be called on the main thread, with a live `NSView`.
    pub fn place(ns_view: *mut c_void, placement: Placement, moved: bool, appears: bool) {
        // SAFETY: the pointer comes from the toolkit's window handle for a
        // window that is alive for the duration of this call, and we are on
        // the main thread (the toolkit only hands out handles there). The
        // selectors and argument types are those of NSView / NSWindow.
        unsafe {
            let view = ns_view as *mut AnyObject;
            if view.is_null() {
                return;
            }
            let window: *mut AnyObject = msg_send![view, window];
            if window.is_null() {
                return;
            }
            let on_top = placement.layer == Layer::Above;
            let level = if on_top { FLOATING_LEVEL } else { NORMAL_LEVEL };
            let _: () = msg_send![window, setLevel: level];
            // A window that hides when another app comes forward would
            // defeat the purpose.
            let _: () = msg_send![window, setHidesOnDeactivate: false];
            let mut behavior = 0;
            if placement.all_desktops {
                behavior |= CAN_JOIN_ALL_SPACES;
            }
            if on_top {
                behavior |= FULL_SCREEN_AUXILIARY;
            }
            let _: () = msg_send![window, setCollectionBehavior: behavior];

            let nil: *mut AnyObject = std::ptr::null_mut();
            match placement.layer {
                Layer::Hidden if moved => {
                    let _: () = msg_send![window, orderOut: nil];
                }
                Layer::Behind if moved => {
                    let _: () = msg_send![window, orderBack: nil];
                }
                _ if appears => {
                    let _: () = msg_send![window, orderFrontRegardless];
                }
                _ => {}
            }
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::Layer;
    use anyhow::{bail, Result};

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const HWND_TOP: isize = 0;
    const HWND_BOTTOM: isize = 1;
    const HWND_TOPMOST: isize = -1;
    const HWND_NOTOPMOST: isize = -2;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SW_SHOWMINNOACTIVE: i32 = 7;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowPos(
            hwnd: isize,
            insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn ShowWindow(hwnd: isize, command: i32) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
    }

    pub fn place(hwnd: isize, layer: Layer, moved: bool, appears: bool) -> Result<()> {
        // SAFETY (all calls): plain Win32 calls on a window of this process
        // that is alive for the duration of the call.
        if layer == Layer::Hidden {
            if moved {
                unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
            }
            return Ok(());
        }
        if appears && unsafe { IsIconic(hwnd) } != 0 {
            unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        }
        match layer {
            Layer::Above => order(hwnd, HWND_TOPMOST),
            Layer::Behind if moved => order(hwnd, HWND_BOTTOM),
            Layer::Behind => Ok(()),
            _ => {
                order(hwnd, HWND_NOTOPMOST)?;
                if appears {
                    order(hwnd, HWND_TOP)?;
                }
                Ok(())
            }
        }
    }

    fn order(hwnd: isize, after: isize) -> Result<()> {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if unsafe { SetWindowPos(hwnd, after, 0, 0, 0, 0, flags) } == 0 {
            bail!("SetWindowPos failed");
        }
        Ok(())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use super::{Layer, Owned, Placement};
    use anyhow::{Context, Result};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask, PropMode,
        StackMode,
    };
    use x11rb::wrapper::ConnectionExt as _;

    /// `_NET_WM_DESKTOP` of a window that is on all of them.
    const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;
    const ICONIC_STATE: u32 = 3;
    const SOURCE_APPLICATION: u32 = 1;
    /// Requests on behalf of the user, which are not second-guessed.
    const SOURCE_PAGER: u32 = 2;

    pub fn place(
        window: u32,
        placement: Placement,
        owned: Owned,
        moved: bool,
        appears: bool,
    ) -> Result<()> {
        let (conn, screen_num) = x11rb::connect(None).context("could not connect to X11")?;
        let root = conn.setup().roots[screen_num].root;
        let atom = |name: &str| -> Result<u32> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let tell_window_manager = |kind: u32, data: [u32; 5]| -> Result<()> {
            conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ClientMessageEvent::new(32, window, kind, data),
            )?;
            Ok(())
        };

        // For a window that is not mapped yet the properties are read when it
        // is; for a mapped window the window manager wants a client message.
        // Doing both covers either order.
        if owned.layer {
            let net_wm_state = atom("_NET_WM_STATE")?;
            let above = atom("_NET_WM_STATE_ABOVE")?;
            let below = atom("_NET_WM_STATE_BELOW")?;
            // Taking away comes first: a window cannot be both.
            let mut states = [
                (above, placement.layer == Layer::Above),
                (below, placement.layer == Layer::Behind),
            ];
            states.sort_by_key(|&(_, on)| on);
            for (state, on) in states {
                if on {
                    conn.change_property32(
                        PropMode::APPEND,
                        window,
                        net_wm_state,
                        AtomEnum::ATOM,
                        &[state],
                    )?;
                }
                tell_window_manager(net_wm_state, [on as u32, state, 0, SOURCE_APPLICATION, 0])?;
            }
        }
        if owned.all_desktops {
            let net_wm_desktop = atom("_NET_WM_DESKTOP")?;
            let desktop = if placement.all_desktops {
                conn.change_property32(
                    PropMode::REPLACE,
                    window,
                    net_wm_desktop,
                    AtomEnum::CARDINAL,
                    &[ALL_DESKTOPS],
                )?;
                ALL_DESKTOPS
            } else {
                let current = atom("_NET_CURRENT_DESKTOP")?;
                conn.get_property(false, root, current, AtomEnum::CARDINAL, 0, 1)?
                    .reply()?
                    .value32()
                    .and_then(|mut v| v.next())
                    .unwrap_or(0)
            };
            tell_window_manager(net_wm_desktop, [desktop, SOURCE_APPLICATION, 0, 0, 0])?;
        }
        if placement.layer == Layer::Hidden && moved {
            tell_window_manager(atom("WM_CHANGE_STATE")?, [ICONIC_STATE, 0, 0, 0, 0])?;
        } else if appears {
            // Window managers focus a window that comes back. There is no
            // asking them not to, so whoever has the focus now gets it back
            // (they handle the two requests in order).
            let net_active_window = atom("_NET_ACTIVE_WINDOW")?;
            let focused = conn
                .get_property(false, root, net_active_window, AtomEnum::WINDOW, 0, 1)?
                .reply()?
                .value32()
                .and_then(|mut v| v.next())
                .filter(|&w| w != 0 && w != window);
            conn.map_window(window)?;
            if let Some(focused) = focused {
                conn.send_event(
                    false,
                    root,
                    EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                    ClientMessageEvent::new(
                        32,
                        focused,
                        net_active_window,
                        [SOURCE_PAGER, 0, 0, 0, 0],
                    ),
                )?;
            }
            conn.configure_window(
                window,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        conn.flush()?;
        // Round-trip so the requests are processed before we disconnect.
        conn.get_input_focus()?.reply()?;
        Ok(())
    }
}
