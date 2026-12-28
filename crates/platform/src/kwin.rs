//! Placing our window on KDE Plasma under Wayland.
//!
//! Wayland itself has no way for an application to say "keep me on top" or
//! "show me on every desktop", but KWin, Plasma's window manager, runs small
//! scripts handed to it over D-Bus, and those can. Ours only ever touches the
//! one window with our process id and title.

use crate::window::{Layer, Owned, Placement};
use anyhow::{Context, Result};
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use zbus::blocking::Connection;

const SERVICE: &str = "org.kde.KWin";
/// What KWin knows our script as. Always the same, so that each replaces the
/// one before, including one left behind by an earlier run of the app.
const SCRIPT_NAME: &str = "better-basic-tts";

/// Hands scripts to KWin, one after the other, on a thread of its own.
pub struct Kwin {
    scripts: Sender<String>,
}

impl Kwin {
    pub fn start() -> Self {
        let (scripts, waiting) = channel::<String>();
        std::thread::spawn(move || {
            let connection = match Connection::session() {
                Ok(connection) => connection,
                Err(e) => {
                    log::warn!("cannot place the window: no D-Bus session ({e})");
                    return;
                }
            };
            for script in waiting {
                if let Err(e) = run(&connection, &script) {
                    log::warn!("KWin did not place the window: {e:#}");
                }
            }
        });
        Self { scripts }
    }

    pub fn run(&self, script: String) {
        let _ = self.scripts.send(script);
    }
}

/// The script that puts the window where `placement` says.
///
/// It stays loaded until the next one: at start-up the window may not have
/// appeared yet, so it also waits for that.
pub fn script(pid: u32, title: &str, placement: Placement, owned: Owned, activate: bool) -> String {
    let title = format!("{title:?}");
    let Placement {
        layer,
        all_desktops,
    } = placement;
    let mut steps = String::new();
    let mut step = |code: &str| {
        steps.push_str("    ");
        steps.push_str(code);
        steps.push('\n');
    };
    if owned.all_desktops {
        step(&format!("window.onAllDesktops = {all_desktops};"));
        if all_desktops {
            // Plasma's Activities are another kind of virtual desktop; an
            // empty list means all of them.
            step("window.activities = [];");
        }
    }
    if owned.layer {
        // Neither first: a window cannot be both.
        step("window.keepAbove = false;");
        step("window.keepBelow = false;");
        match layer {
            Layer::Above => step("window.keepAbove = true;"),
            Layer::Behind => step("window.keepBelow = true;"),
            Layer::Normal => step("if (workspace.raiseWindow) workspace.raiseWindow(window);"),
            Layer::Hidden => {}
        }
        step(&format!("window.minimized = {};", layer == Layer::Hidden));
    }
    if activate {
        step("window.minimized = false;");
        step("if (!window.onAllDesktops && window.desktops) window.desktops = [workspace.currentDesktop];");
        // The second name is that of Plasma 5.
        step("if (\"activeWindow\" in workspace) workspace.activeWindow = window;");
        step("else workspace.activeClient = window;");
    }
    format!(
        "\
function place(window) {{
    if (window.pid !== {pid} || window.caption !== {title}) return;
{steps}}}
// The second names are those of Plasma 5.
(workspace.windowList ? workspace.windowList() : workspace.clientList()).forEach(place);
(workspace.windowAdded || workspace.clientAdded).connect(place);
"
    )
}

fn run(connection: &Connection, script: &str) -> Result<()> {
    // KWin takes the name of a file, which it has read once `run` returns.
    let file = tempfile::Builder::new()
        .prefix("better-basic-tts-")
        .suffix(".js")
        .tempfile()
        .context("could not write the script")?;
    std::fs::write(file.path(), script).context("could not write the script")?;
    load_and_run(connection, file.path())
}

fn load_and_run(connection: &Connection, file: &Path) -> Result<()> {
    let scripting = |method: &str, arguments: &[&str]| {
        let interface = Some("org.kde.kwin.Scripting");
        match arguments {
            [one] => connection.call_method(Some(SERVICE), "/Scripting", interface, method, one),
            [one, two] => {
                connection.call_method(Some(SERVICE), "/Scripting", interface, method, &(one, two))
            }
            _ => unreachable!("these methods take one or two arguments"),
        }
    };
    scripting("unloadScript", &[SCRIPT_NAME])?;
    let file = file.to_str().context("unusual temp directory")?;
    let id: i32 = scripting("loadScript", &[file, SCRIPT_NAME])?
        .body()
        .deserialize()?;
    connection.call_method(
        Some(SERVICE),
        format!("/Scripting/Script{id}"),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(layer: Layer, all_desktops: bool, owned: Owned, activate: bool) -> String {
        let placement = Placement {
            layer,
            all_desktops,
        };
        script(42, "A \"title\"", placement, owned, activate)
    }

    #[test]
    fn touches_only_our_window_and_what_we_own() {
        let nothing = placed(Layer::Normal, false, Owned::default(), false);
        assert!(nothing.contains(r#"window.pid !== 42 || window.caption !== "A \"title\"""#));
        assert!(!nothing.contains("window.minimized"), "{nothing}");
        assert!(!nothing.contains("onAllDesktops"), "{nothing}");
        assert!(!nothing.contains("activeWindow"), "{nothing}");
    }

    #[test]
    fn hides_and_comes_back() {
        let owned = Owned {
            layer: true,
            all_desktops: true,
        };
        let hidden = placed(Layer::Hidden, true, owned, false);
        assert!(hidden.contains("window.minimized = true;"));
        assert!(!hidden.contains("keepAbove = true"));
        let shown = placed(Layer::Above, true, owned, false);
        assert!(shown.contains("window.minimized = false;"));
        assert!(shown.contains("window.keepAbove = true;"));
        assert!(shown.contains("window.onAllDesktops = true;"));
        assert!(!shown.contains("activeWindow"), "must not take the focus");
    }
}
