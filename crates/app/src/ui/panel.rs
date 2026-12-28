//! The control panel: six buttons, a line that shows how far along the text
//! is, and nothing to learn.
//!
//! ```text
//! ┌────────────────────────────────────────────────┐
//! │ ✕            TextEdit               1.2×   ⚙   │
//! │ [🐢]  [⏪]  [⏯]  [⏹]  [⏩]  [🐇]                │
//! │ ━━━━━━●─────────────────────────────────────── │
//! │ The sentence being read right now…      3 / 42 │
//! └────────────────────────────────────────────────┘
//! ```

use crate::assets::Glyph;
use crate::state::{self, Tts};
use bbtts_core::{PlayerSnapshot, Status};
use bbtts_platform::hotkeys::Action as Do;
use gpui_kit::assets::IconName;
use gpui_kit::base::slider::{Slider, SliderEvent, SliderIndicator, SliderState, SliderTrack};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::{Duration, Instant};

/// The window's title. The window manager is told to look for it (see
/// `bbtts_platform::window`), so no other window of ours may have the same.
pub const TITLE: &str = "Better Basic TTS";
pub const PANEL_WIDTH: f32 = 412.0;
pub const PANEL_HEIGHT: f32 = 156.0;
/// Diameter of the dot on the position line.
const DOT: f32 = 10.0;

actions!(
    panel,
    [
        PlayPause,
        Stop,
        Previous,
        Next,
        Slower,
        Faster,
        SpeakClipboard,
        OpenSettings
    ]
);

const CONTEXT: &str = "ControlPanel";

/// Keys that work while the panel has focus.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("space", PlayPause, Some(CONTEXT)),
        KeyBinding::new("escape", Stop, Some(CONTEXT)),
        KeyBinding::new("left", Previous, Some(CONTEXT)),
        KeyBinding::new("right", Next, Some(CONTEXT)),
        KeyBinding::new("down", Slower, Some(CONTEXT)),
        KeyBinding::new("up", Faster, Some(CONTEXT)),
        KeyBinding::new("-", Slower, Some(CONTEXT)),
        KeyBinding::new("=", Faster, Some(CONTEXT)),
    ]);
    // Paste-to-speak and the conventional settings shortcut.
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-v", SpeakClipboard, Some(CONTEXT)),
        KeyBinding::new("cmd-,", OpenSettings, Some(CONTEXT)),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-v", SpeakClipboard, Some(CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, Some(CONTEXT)),
    ]);
}

pub struct Panel {
    focus: FocusHandle,
    position: Entity<SliderState>,
    scrub: Option<Scrub>,
    _subscription: Subscription,
}

/// The dot is where the user put it rather than where the player is.
struct Scrub {
    at: f32,
    /// Let go: the sentence the player has been sent to, and when. The dot
    /// waits for the player to get there instead of jumping back meanwhile.
    sent: Option<(usize, Instant)>,
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Window systems can drop "keep on top" when a window changes
        // state; ask again whenever ours becomes active or inactive.
        cx.observe_window_activation(window, |_, window, cx| {
            let active = window.is_window_active();
            cx.defer(move |cx| state::panel_activation_changed(active, cx));
        })
        .detach();
        let position = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let _subscription = cx.subscribe(&position, Self::on_scrub);
        Self {
            focus,
            position,
            scrub: None,
            _subscription,
        }
    }

    /// Dragging only looks: the line below shows the sentence under the dot.
    /// Letting go is what moves the player, so that a drag across a long text
    /// does not start a hundred sentences.
    fn on_scrub(&mut self, _: Entity<SliderState>, event: &SliderEvent, cx: &mut Context<Self>) {
        self.scrub = Some(match event {
            SliderEvent::Change(value) => Scrub {
                at: value.end(),
                sent: None,
            },
            SliderEvent::Release(value) => {
                let at = value.end();
                let player = &cx.global::<Tts>().player;
                let (index, _) = player.snapshot().outline.locate(at);
                player.seek(at);
                Scrub {
                    at,
                    sent: Some((index, Instant::now())),
                }
            }
        });
        cx.notify();
    }

    /// Where the dot belongs, and the sentence there if the user is looking
    /// for a place.
    fn dot(&mut self, snap: &PlayerSnapshot) -> (f32, Option<usize>) {
        if let Some((index, since)) = self.scrub.as_ref().and_then(|s| s.sent) {
            if snap.index == index || since.elapsed() > Duration::from_millis(500) {
                self.scrub = None;
            }
        }
        match &self.scrub {
            Some(scrub) if snap.total > 0 => (scrub.at, Some(snap.outline.locate(scrub.at).0)),
            _ => (snap.progress, None),
        }
    }
}

fn format_rate(rate: f32) -> String {
    // "1.25×", "1.5×", "2.0×"
    let hundredths = (rate * 100.0).round() as i32;
    if hundredths % 10 == 0 {
        format!("{:.1}×", hundredths as f32 / 100.0)
    } else {
        format!("{:.2}×", hundredths as f32 / 100.0)
    }
}

/// One of the six big buttons.
fn transport(
    id: &'static str,
    glyph: Glyph,
    tooltip: &'static str,
    action: Do,
    enabled: bool,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .id(id)
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .h(px(54.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .text_color(theme.foreground)
        .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx))
        .map(|this| {
            if enabled {
                this.cursor_pointer()
                    .hover(|s| s.bg(theme.secondary_hover))
                    .active(|s| s.bg(theme.secondary_active))
                    .on_click(move |_, _, cx| state::perform(action, cx))
            } else {
                this.opacity(0.38)
            }
        })
        .child(glyph.icon().size(px(30.)))
}

/// A thin line with a dot on it: how far along the text is.
fn position_line(state: &Entity<SliderState>, at: f32, loaded: bool, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    Slider::new(state)
        .disabled(!loaded)
        .accessibility_label("Position in the text")
        .w_full()
        .child(
            // Taller than what is drawn, so it is easy to hit.
            SliderTrack::new(state)
                .disabled(!loaded)
                .flex()
                .items_center()
                .w_full()
                .h(px(16.))
                .when(loaded, |this| this.cursor_pointer())
                .child(
                    SliderIndicator::new(state)
                        .relative()
                        .w_full()
                        .h(px(3.))
                        .rounded_full()
                        .bg(theme.border)
                        .when(loaded, |this| {
                            this.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .h_full()
                                    .w(relative(at))
                                    .rounded_full()
                                    .bg(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px((3. - DOT) / 2.))
                                    .left(relative(at))
                                    // Stays within the line at both ends.
                                    .ml(px(-DOT * at))
                                    .size(px(DOT))
                                    .rounded_full()
                                    .bg(theme.foreground),
                            )
                        }),
                ),
        )
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = cx.global::<Tts>().snapshot();
        let (dot, looking_at) = self.dot(&snap);
        if self.position.read(cx).value().end() != dot {
            self.position
                .update(cx, |state, cx| state.set_value(dot, window, cx));
        }
        let tts = cx.global::<Tts>();
        let theme = cx.theme();

        let active = snap.is_active();
        let loaded = snap.total > 0;
        let title: SharedString = if loaded && !snap.title.is_empty() {
            snap.title.clone().into()
        } else {
            TITLE.into()
        };

        // What the line under the buttons says, most urgent first.
        let problem = snap
            .error
            .clone()
            .or_else(|| tts.notice.clone())
            .or_else(|| tts.warning.clone())
            .or_else(|| tts.settings_problem.clone())
            .or_else(|| tts.audio_problem.clone());
        // While the dot is being dragged: the sentence it is on.
        let sentence = match looking_at {
            Some(index) => snap
                .outline
                .utterances()
                .get(index)
                .map(|u| u.display.clone()),
            None => snap.current.clone(),
        };
        let (status_text, status_is_problem): (SharedString, bool) = match (&problem, &sentence) {
            (Some(problem), _) => (problem.clone().into(), true),
            (None, Some(sentence)) if loaded => (sentence.replace('\n', " ").into(), false),
            _ => {
                let shortcut = tts.settings.shortcuts.speak_selection.trim();
                let hint = if shortcut.is_empty() || !tts.hotkey_problems.is_empty() {
                    "Press play to read the clipboard.".to_string()
                } else {
                    format!("Select text, then press {shortcut}.")
                };
                (hint.into(), false)
            }
        };
        let shown = looking_at.unwrap_or(snap.index) + 1;
        let counter: Option<SharedString> =
            loaded.then(|| format!("{shown} / {}", snap.total).into());

        let (play_icon, play_tip) = match snap.status {
            Status::Playing | Status::Loading => (Glyph::Pause, "Pause (Space)"),
            Status::Paused => (Glyph::Play, "Resume (Space)"),
            Status::Idle if loaded && snap.index > 0 => (Glyph::Play, "Play from here (Space)"),
            Status::Idle if loaded => (Glyph::Play, "Play from the start (Space)"),
            Status::Idle => (Glyph::Play, "Read the clipboard (Space)"),
        };
        let can_slow = snap.rate > bbtts_core::settings::MIN_RATE + 1e-4;
        let can_fast = snap.rate < bbtts_core::settings::MAX_RATE - 1e-4;

        v_flex()
            .id("control-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .capture_any_mouse_down(|_, _, cx| cx.defer(state::hold_panel))
            .on_action(|_: &PlayPause, _, cx| state::perform(Do::PauseResume, cx))
            .on_action(|_: &Stop, _, cx| state::perform(Do::Stop, cx))
            .on_action(|_: &Previous, _, cx| state::perform(Do::Previous, cx))
            .on_action(|_: &Next, _, cx| state::perform(Do::Next, cx))
            .on_action(|_: &Slower, _, cx| state::perform(Do::Slower, cx))
            .on_action(|_: &Faster, _, cx| state::perform(Do::Faster, cx))
            .on_action(|_: &SpeakClipboard, _, cx| state::perform(Do::SpeakClipboard, cx))
            .on_action(|_: &OpenSettings, _, cx| super::settings::open(cx))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                TitleBar::new().child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_center()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .id("rate")
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .tooltip(|window, cx| {
                                    Tooltip::new("Speed. Change it with the turtle and the rabbit.")
                                        .build(window, cx)
                                })
                                .child(format_rate(snap.rate)),
                        )
                        .child(
                            Button::new("settings")
                                .ghost()
                                .small()
                                .icon(Icon::new(IconName::Settings))
                                .tooltip("Settings")
                                .on_click(|_, _, cx| super::settings::open(cx)),
                        ),
                ),
            )
            .child(
                h_flex()
                    .px_3()
                    .pt_2()
                    .gap_2()
                    .child(transport(
                        "slower",
                        Glyph::Turtle,
                        "Slower (↓)",
                        Do::Slower,
                        can_slow,
                        cx,
                    ))
                    .child(transport(
                        "previous",
                        Glyph::Rewind,
                        "Previous sentence (←)",
                        Do::Previous,
                        active,
                        cx,
                    ))
                    .child(transport(
                        "play-pause",
                        play_icon,
                        play_tip,
                        Do::PauseResume,
                        true,
                        cx,
                    ))
                    .child(transport(
                        "stop",
                        Glyph::Stop,
                        "Stop (Esc)",
                        Do::Stop,
                        active,
                        cx,
                    ))
                    .child(transport(
                        "next",
                        Glyph::Forward,
                        "Next sentence (→)",
                        Do::Next,
                        active,
                        cx,
                    ))
                    .child(transport(
                        "faster",
                        Glyph::Rabbit,
                        "Faster (↑)",
                        Do::Faster,
                        can_fast,
                        cx,
                    )),
            )
            .child(
                div()
                    .px_3()
                    .pt_1()
                    .child(position_line(&self.position, dot, loaded, cx)),
            )
            .child(
                h_flex()
                    .px_3()
                    .pt_0p5()
                    .pb_2()
                    .gap_3()
                    .items_start()
                    .text_xs()
                    .child(
                        div()
                            .id("status")
                            .flex_1()
                            .min_w_0()
                            // Problems get two lines; they tend to be longer
                            // and matter more than the sentence preview.
                            .map(|this| {
                                if status_is_problem {
                                    this.line_clamp(2)
                                } else {
                                    this.truncate()
                                }
                            })
                            .text_color(if status_is_problem {
                                theme.danger
                            } else {
                                theme.muted_foreground
                            })
                            .tooltip({
                                let full = status_text.clone();
                                move |window, cx| Tooltip::new(full.clone()).build(window, cx)
                            })
                            .child(status_text),
                    )
                    .when(snap.status == Status::Loading, |this| {
                        // The engine is preparing the sentence (a neural
                        // model may take a few seconds the first time).
                        this.child(Spinner::new().small().color(theme.muted_foreground))
                    })
                    .when_some(counter, |this, counter| {
                        this.child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.muted_foreground)
                                .child(counter),
                        )
                    }),
            )
    }
}
