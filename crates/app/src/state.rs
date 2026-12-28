//! Application state shared by the control panel and the settings window.
//!
//! [`Tts`] is a GPUI global. Everything that happens outside the UI thread —
//! the player changing state, a global shortcut, a request from the command
//! line, a finished selection capture — arrives as an [`Event`] on one
//! channel and is handled on the UI thread by [`handle_event`].

use bbtts_core::engine::Voice;
use bbtts_core::player::output::{AudioOutput, DeviceOutput, SilentOutput};
use bbtts_core::player::PlayerConfig;
use bbtts_core::settings::WhenIdle;
use bbtts_core::text::Input;
use bbtts_core::{EngineRegistry, Player, PlayerSnapshot, Settings, Status};
use bbtts_platform::hotkeys::{Action, Hotkeys};
use bbtts_platform::ipc::Request;
use bbtts_platform::selection::{self, Capture, Captured, CopyRequest};
use bbtts_platform::window::{Layer, Placement, Placer};
use gpui_kit::{App, AsyncApp, Global};
use std::path::PathBuf;
use std::time::Duration;

/// How long the panel stays after the last word, if it is to go away then.
/// Long enough to start something else without it flickering.
const LINGER: Duration = Duration::from_secs(2);
/// The same when there is a message to read.
const LINGER_MESSAGE: Duration = Duration::from_secs(6);

pub enum Event {
    PlayerChanged,
    Hotkey(Action),
    Ipc(Request),
    /// A background capture of the selection / clipboard finished.
    Captured(Result<Captured, String>),
    /// The selection can only be read by simulating a copy, which has to be
    /// triggered from the UI thread.
    NeedsCopy(CopyRequest),
    /// Text has been turned into sentences (possibly by a plugin) and can
    /// be read. The string is the title to show.
    Prepared(bbtts_core::text::Prepared, String),
    /// The voices of an engine were listed (engine id, voices).
    Voices(String, Vec<Voice>),
}

pub struct Tts {
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub registry: EngineRegistry,
    pub player: Player,
    /// Voices of the active engine.
    pub voices: Vec<Voice>,
    /// A short message for the panel ("No text is selected.").
    pub notice: Option<String>,
    /// Something about the text being read that the user should know, such
    /// as a plugin that failed. Stays until the next text.
    pub warning: Option<String>,
    /// Problems found at start-up or when applying settings.
    pub settings_problem: Option<String>,
    pub hotkey_problems: Vec<String>,
    pub audio_problem: Option<String>,
    hotkeys: Option<Hotkeys>,
    events: flume::Sender<Event>,
    /// The last state of the player the windows were drawn with.
    drawn: PlayerSnapshot,
    /// The control panel window.
    pub panel: Option<gpui_kit::AnyWindowHandle>,
    placer: Placer,
    presence: Presence,
}

impl Global for Tts {}

/// Whether the panel is there or out of the way (see [`WhenIdle`]).
#[derive(Default)]
struct Presence {
    away: bool,
    /// The user has turned to the panel (opened it, clicked on it), and it
    /// has had the focus since. The focus alone says little: a window that is
    /// on every virtual desktop is given it on the way to an empty one.
    held: bool,
    /// The message the panel was last brought up for.
    message: Option<String>,
    /// Counts reasons to stay. A leave that was scheduled before the latest
    /// one is off.
    reasons: u64,
    leaving: bool,
}

impl Tts {
    pub fn snapshot(&self) -> PlayerSnapshot {
        self.player.snapshot()
    }

    fn player_config(&self) -> PlayerConfig {
        PlayerConfig::from_settings(&self.settings, self.registry.resolve(&self.settings.engine))
    }

    /// List the active engine's voices in the background: a neural engine
    /// may need seconds to load before it can answer.
    fn reload_voices(&self) {
        let Some(engine) = self.registry.resolve(&self.settings.engine) else {
            return;
        };
        let events = self.events.clone();
        std::thread::spawn(move || {
            let mut voices = engine.voices().unwrap_or_else(|e| {
                log::warn!("could not list voices: {e:#}");
                Vec::new()
            });
            voices.sort_by_key(|v| v.label().to_lowercase());
            let _ = events.send(Event::Voices(engine.id().to_string(), voices));
        });
    }

    fn active_engine_id(&self) -> Option<String> {
        self.registry
            .resolve(&self.settings.engine)
            .map(|e| e.id().to_string())
    }

    fn apply_hotkeys(&mut self) {
        let s = &self.settings.shortcuts;
        let bindings = [
            (Action::SpeakSelection, s.speak_selection.clone()),
            (Action::Toggle, s.toggle.clone()),
            (Action::SpeakClipboard, s.speak_clipboard.clone()),
            (Action::PauseResume, s.pause_resume.clone()),
            (Action::Stop, s.stop.clone()),
            (Action::Previous, s.previous.clone()),
            (Action::Next, s.next.clone()),
            (Action::Slower, s.slower.clone()),
            (Action::Faster, s.faster.clone()),
        ];
        if self.hotkeys.is_none() {
            let events = self.events.clone();
            match Hotkeys::new(move |action| {
                let _ = events.send(Event::Hotkey(action));
            }) {
                Ok(h) => self.hotkeys = Some(h),
                Err(e) => {
                    self.hotkey_problems = vec![format!("{e:#}")];
                    return;
                }
            }
        }
        if let Some(hotkeys) = &mut self.hotkeys {
            self.hotkey_problems = hotkeys.apply(&bindings);
        }
    }
}

/// Build the global state. Must run on the UI thread, inside the GPUI app.
pub fn init(settings_path: PathBuf, cx: &mut App) {
    let (settings, settings_problem) = match Settings::load(&settings_path) {
        Ok(s) => (s, None),
        Err(e) => (
            Settings::default(),
            Some(format!(
                "{e:#}. Using defaults; the file was left untouched."
            )),
        ),
    };
    let registry = EngineRegistry::detect(&settings.engines);

    let (events, rx) = flume::unbounded::<Event>();

    // Fall back to a silent output so the controls still work (and the
    // problem is visible) on machines without an audio device.
    // BBTTS_AUDIO=off does the same on purpose (demos, UI tests).
    let muted = std::env::var("BBTTS_AUDIO").is_ok_and(|v| v == "off");
    let audio_problem = if muted {
        None
    } else {
        DeviceOutput::probe().err().map(|e| format!("{e:#}"))
    };
    let silent = muted || audio_problem.is_some();
    let config = PlayerConfig::from_settings(&settings, registry.resolve(&settings.engine));
    let notify = events.clone();
    let player = Player::new(
        move || -> Box<dyn AudioOutput> {
            if silent {
                Box::new(SilentOutput::new())
            } else {
                Box::new(DeviceOutput::new())
            }
        },
        config,
        settings.rate,
        move |_| {
            let _ = notify.send(Event::PlayerChanged);
        },
    );

    let mut tts = Tts {
        settings,
        settings_path,
        registry,
        player,
        voices: Vec::new(),
        notice: None,
        warning: None,
        settings_problem,
        hotkey_problems: Vec::new(),
        audio_problem,
        hotkeys: None,
        events,
        drawn: PlayerSnapshot::default(),
        panel: None,
        placer: Placer::new(crate::ui::panel::TITLE),
        presence: Presence {
            // It was just opened.
            held: true,
            ..Presence::default()
        },
    };
    tts.reload_voices();
    tts.apply_hotkeys();
    for problem in &tts.hotkey_problems {
        log::warn!("{problem}");
    }
    cx.set_global(tts);
    apply_appearance(cx);

    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(event) = rx.recv_async().await {
            cx.update(|cx| handle_event(event, cx));
        }
    })
    .detach();
}

/// A sender for events from other threads (IPC, tests).
pub fn event_sender(cx: &App) -> flume::Sender<Event> {
    cx.global::<Tts>().events.clone()
}

fn handle_event(event: Event, cx: &mut App) {
    match event {
        Event::PlayerChanged => {
            // The turtle / rabbit buttons change the rate inside the player;
            // remember it for next time.
            let tts = cx.global_mut::<Tts>();
            let snapshot = tts.snapshot();
            let drawn = std::mem::replace(&mut tts.drawn, snapshot.clone());
            let only_moved = PlayerSnapshot {
                progress: snapshot.progress,
                ..drawn
            } == snapshot;
            if only_moved {
                // Several times a second while reading: draw nothing but the
                // panel.
                if let Some(panel) = tts.panel {
                    let _ = panel.update(cx, |_, window, _| window.refresh());
                }
                return;
            }
            let rate = snapshot.rate;
            if (tts.settings.rate - rate).abs() > 1e-4 {
                tts.settings.rate = rate;
                save(tts);
            }
            if snapshot.status == Status::Playing {
                tts.notice = None;
            }
        }
        Event::Hotkey(action) => {
            perform(action, cx);
            return;
        }
        Event::Ipc(request) => {
            match request {
                Request::Show => show_panel(cx),
                Request::SpeakSelection => perform(Action::SpeakSelection, cx),
                Request::Toggle => perform(Action::Toggle, cx),
                Request::SpeakClipboard => perform(Action::SpeakClipboard, cx),
                Request::Speak(text) => speak_text(Input::plain(text), "Text", cx),
                Request::SpeakHtml(html) => speak_text(Input::rich("", html), "Text", cx),
                Request::PauseResume => perform(Action::PauseResume, cx),
                Request::Stop => perform(Action::Stop, cx),
                Request::Previous => perform(Action::Previous, cx),
                Request::Next => perform(Action::Next, cx),
                Request::Slower => perform(Action::Slower, cx),
                Request::Faster => perform(Action::Faster, cx),
            }
            return;
        }
        Event::Prepared(prepared, title) => {
            let tts = cx.global_mut::<Tts>();
            tts.warning = prepared.warning;
            if prepared.utterances.is_empty() {
                tts.notice = Some("There is no text to read.".into());
            } else {
                tts.player.speak(prepared.utterances, title);
            }
        }
        Event::Voices(engine_id, voices) => {
            let tts = cx.global_mut::<Tts>();
            // Ignore answers for an engine the user has since switched away from.
            if tts.active_engine_id().as_deref() == Some(engine_id.as_str()) {
                tts.voices = voices;
            }
        }
        Event::NeedsCopy(request) => {
            let tts = cx.global_mut::<Tts>();
            match request.press() {
                // Waiting for the clipboard happens off the UI thread.
                Ok(in_flight) => capture(tts, move || in_flight.finish()),
                Err(e) => tts.notice = Some(format!("{e:#}")),
            }
        }
        Event::Captured(result) => match result {
            Ok(captured) => {
                let title = captured.source.unwrap_or_else(|| "Selection".to_string());
                speak_text(
                    Input::rich(captured.text, captured.html.unwrap_or_default()),
                    &title,
                    cx,
                );
                return;
            }
            Err(message) => {
                cx.global_mut::<Tts>().notice = Some(message);
            }
        },
    }
    update_presence(cx);
    cx.refresh_windows();
}

/// Do what a button or shortcut asks for.
pub fn perform(action: Action, cx: &mut App) {
    let tts = cx.global_mut::<Tts>();
    let snapshot = tts.snapshot();
    // One key for everything is one of two others, whichever fits.
    let action = match action {
        Action::Toggle if snapshot.is_active() => Action::PauseResume,
        Action::Toggle => Action::SpeakSelection,
        other => other,
    };
    match action {
        Action::Toggle => unreachable!("replaced above"),
        Action::SpeakSelection => {
            // Like the system shortcut on macOS: the same key starts and stops.
            if snapshot.is_active() {
                tts.player.stop();
            } else {
                tts.notice = None;
                let events = tts.events.clone();
                std::thread::spawn(move || {
                    let event = match selection::capture_selection() {
                        Ok(Capture::Done(captured)) => Event::Captured(Ok(captured)),
                        Ok(Capture::NeedsCopy(request)) => Event::NeedsCopy(request),
                        Err(e) => Event::Captured(Err(format!("{e:#}"))),
                    };
                    let _ = events.send(event);
                });
            }
        }
        Action::SpeakClipboard => capture(tts, selection::clipboard),
        Action::PauseResume => {
            if snapshot.total == 0 {
                // Nothing loaded yet: the play button reads the clipboard.
                capture(tts, selection::clipboard);
            } else {
                tts.player.toggle_pause();
            }
        }
        Action::Stop => tts.player.stop(),
        Action::Previous => tts.player.previous(),
        Action::Next => tts.player.next(),
        Action::Slower => tts.player.slower(),
        Action::Faster => tts.player.faster(),
    }
    cx.refresh_windows();
}

/// Run a (blocking) capture on a background thread.
fn capture(tts: &mut Tts, f: impl FnOnce() -> anyhow::Result<Captured> + Send + 'static) {
    tts.notice = None;
    let events = tts.events.clone();
    std::thread::spawn(move || {
        let result = f().map_err(|e| format!("{e:#}"));
        let _ = events.send(Event::Captured(result));
    });
}

/// Interpret `input` with the current settings and start reading it.
///
/// Interpreting happens off the UI thread: a plugin is a separate program
/// and may take a moment.
pub fn speak_text(input: Input, title: &str, cx: &mut App) {
    let tts = cx.global_mut::<Tts>();
    tts.notice = None;
    tts.warning = None;
    let settings = tts.settings.clone();
    let events = tts.events.clone();
    let title = title.to_string();
    std::thread::spawn(move || {
        let prepared = settings.prepare_report(input);
        let _ = events.send(Event::Prepared(prepared, title));
    });
    cx.refresh_windows();
}

/// Bring the control panel to the front (explicit request only: reading
/// never activates the panel, so focus stays in the app being read).
pub fn show_panel(cx: &mut App) {
    hold_panel(cx);
    let tts = cx.global_mut::<Tts>();
    tts.placer.activate();
    if let Some(panel) = tts.panel {
        let _ = panel.update(cx, |_, window, _| window.activate_window());
    }
}

/// Switch between light and dark according to the settings.
pub fn apply_appearance(cx: &mut App) {
    use bbtts_core::settings::Appearance;
    use gpui_kit::component::{Theme, ThemeMode};
    match cx.global::<Tts>().settings.appearance {
        Appearance::System => Theme::sync_system_appearance(None, cx),
        Appearance::Light => Theme::change(ThemeMode::Light, None, cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, None, cx),
    }
    cx.refresh_windows();
}

/// Bring the panel up or let it go, whichever is due: with something to read,
/// something to say or the user busy with it, it stays. Call this whenever
/// one of those may have changed.
pub fn update_presence(cx: &mut App) {
    let in_use = panel_in_use(cx, false);
    let tts = cx.global_mut::<Tts>();
    let snapshot = tts.snapshot();
    let message = snapshot.error.clone().or_else(|| tts.notice.clone());
    let new_message = message.is_some() && message != tts.presence.message;
    let has_message = message.is_some();
    tts.presence.message = message;

    if tts.settings.when_idle == WhenIdle::Stay || snapshot.is_active() || in_use {
        stay(cx);
        return;
    }
    if new_message {
        stay(cx);
    }
    let presence = &cx.global::<Tts>().presence;
    if !presence.away && !presence.leaving {
        leave_after(if has_message { LINGER_MESSAGE } else { LINGER }, cx);
    }
}

/// The panel is being used or, if that counts, has the mouse on it.
fn panel_in_use(cx: &mut App, count_mouse: bool) -> bool {
    let tts = cx.global::<Tts>();
    let held = tts.presence.held;
    tts.panel.is_some_and(|panel| {
        panel
            .update(cx, |_, window, _| {
                (held && window.is_window_active()) || (count_mouse && window.is_window_hovered())
            })
            .unwrap_or(false)
    })
}

/// The user has turned to the panel: it stays until they turn away.
pub fn hold_panel(cx: &mut App) {
    cx.global_mut::<Tts>().presence.held = true;
    stay(cx);
}

/// The panel has gained or lost the focus.
pub fn panel_activation_changed(active: bool, cx: &mut App) {
    let tts = cx.global_mut::<Tts>();
    if !active {
        tts.presence.held = false;
    } else if tts.presence.away && tts.settings.when_idle == WhenIdle::Hide {
        // Nobody but the user brings back a hidden window (from the taskbar).
        tts.presence.held = true;
    }
    place_panel(cx);
    update_presence(cx);
}

fn stay(cx: &mut App) {
    let presence = &mut cx.global_mut::<Tts>().presence;
    presence.reasons += 1;
    presence.leaving = false;
    if std::mem::take(&mut presence.away) {
        place_panel(cx);
    }
}

fn leave_after(linger: Duration, cx: &mut App) {
    let presence = &mut cx.global_mut::<Tts>().presence;
    presence.leaving = true;
    let reasons = presence.reasons;
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(linger).await;
        cx.update(|cx| {
            if cx.global::<Tts>().presence.reasons != reasons {
                return;
            }
            if panel_in_use(cx, true) {
                // About to press a button; look again later.
                leave_after(LINGER, cx);
                return;
            }
            let presence = &mut cx.global_mut::<Tts>().presence;
            presence.leaving = false;
            presence.away = true;
            place_panel(cx);
        });
    })
    .detach();
}

/// Put the control panel where it belongs: above other windows, on every
/// virtual desktop, or out of the way, according to the settings.
pub fn place_panel(cx: &mut App) {
    let tts = cx.global::<Tts>();
    let settings = &tts.settings;
    let placement = Placement {
        layer: match settings.when_idle {
            WhenIdle::Behind if tts.presence.away => Layer::Behind,
            WhenIdle::Hide if tts.presence.away => Layer::Hidden,
            _ if settings.always_on_top => Layer::Above,
            _ => Layer::Normal,
        },
        all_desktops: settings.all_desktops,
    };
    let Some(panel) = tts.panel else { return };
    let handle = panel.update(cx, |_, window, _| {
        use raw_window_handle::HasWindowHandle;
        let window: &gpui_kit::Window = window;
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    });
    match handle {
        Ok(Ok(handle)) => {
            if let Err(e) = cx.global_mut::<Tts>().placer.place(handle, placement) {
                log::warn!("could not place the control panel: {e:#}");
            }
        }
        Ok(Err(e)) => log::warn!("no native window handle: {e}"),
        // Closed a moment ago.
        Err(_) => {}
    }
}

/// Look for voices again, if the active engine has a folder the user can
/// put new ones in.
pub fn look_for_new_voices(cx: &mut App) {
    let tts = cx.global::<Tts>();
    if let Some(engine) = tts.registry.resolve(&tts.settings.engine) {
        if engine.voices_dir().is_some() {
            engine.forget_voices();
            tts.reload_voices();
        }
    }
}

/// Change settings, persist them and apply them to the running player.
pub fn update_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let tts = cx.global_mut::<Tts>();
    let before = tts.settings.clone();
    change(&mut tts.settings);
    tts.settings.normalize();
    if tts.settings == before {
        return;
    }
    if tts.settings.engine != before.engine {
        // Voice ids from another engine mean nothing to the new one.
        tts.settings.voice.clear();
        tts.settings.roles.clear_voices();
        tts.voices.clear();
        tts.reload_voices();
    }
    if tts.settings.shortcuts != before.shortcuts {
        tts.apply_hotkeys();
    }
    if (tts.settings.rate - before.rate).abs() > 1e-4 {
        tts.player.set_rate(tts.settings.rate);
    }
    let voice_changed = tts.settings.engine != before.engine
        || tts.settings.voice != before.voice
        || tts.settings.volume != before.volume
        || tts.settings.sentence_pause_ms != before.sentence_pause_ms
        || tts.settings.roles != before.roles;
    if voice_changed {
        tts.player.configure(tts.player_config());
    }
    let place = |s: &Settings| (s.always_on_top, s.all_desktops, s.when_idle);
    let place_changed = place(&tts.settings) != place(&before);
    let appearance_changed = tts.settings.appearance != before.appearance;
    save(tts);
    if place_changed {
        place_panel(cx);
        update_presence(cx);
    }
    if appearance_changed {
        apply_appearance(cx);
    }
    cx.refresh_windows();
}

fn save(tts: &mut Tts) {
    // Never overwrite a file we could not parse; the user may want to fix it.
    if tts.settings_problem.is_some() {
        return;
    }
    if let Err(e) = tts.settings.save(&tts.settings_path) {
        log::error!("could not save settings: {e:#}");
        tts.notice = Some(format!("Could not save settings: {e:#}"));
    }
}

/// Read a short sample with the current voice.
pub fn preview_voice(cx: &mut App) {
    let name = {
        let tts = cx.global::<Tts>();
        tts.voices
            .iter()
            .find(|v| v.id == tts.settings.voice)
            .map(|v| v.name.clone())
    };
    let sample = match name {
        Some(name) => format!("Hello, this is {name}. This is how I sound at the current speed."),
        None => "Hello. This is how the default voice sounds at the current speed.".to_string(),
    };
    speak_text(Input::plain(sample), "Voice preview", cx);
}
