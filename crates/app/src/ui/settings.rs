//! The settings window. Everything that is not needed at a glance lives here.

use crate::state::{self, Tts};
use bbtts_core::settings::{
    Appearance, CodeReading, RoleOverride, RoleStyle, Settings as TtsSettings, WhenIdle, MAX_RATE,
    MIN_RATE, RATE_STEP,
};
use bbtts_core::text::{AngleBrackets, InterpreterKind, TableOrder, UrlMode};
use bbtts_core::Role;
use bbtts_platform::hotkeys::Action as Do;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState, NumberInput};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::setting::{
    NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::component::{v_flex, ActiveTheme as _, Icon, Sizable as _, TitleBar};
use gpui_kit::*;
use std::path::PathBuf;

/// Handle of the open settings window, if any.
#[derive(Default)]
struct SettingsWindow(Option<AnyWindowHandle>);

impl Global for SettingsWindow {}

/// Open the settings window, or bring it forward if it is already open.
pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<SettingsWindow>().and_then(|w| w.0) {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(780.), px(660.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(520.), px(380.))),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(crate::APP_ID.into()),
        ..TitleBar::window_options()
    };
    match open_window(options, cx, |window, cx| {
        window.set_window_title("Better Basic TTS Settings");
        cx.new(|cx| {
            // Back from adding a voice, perhaps.
            cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    cx.defer(state::look_for_new_voices);
                }
            })
            .detach();
            SettingsView
        })
    }) {
        Ok((handle, _)) => cx.set_global(SettingsWindow(Some(handle))),
        Err(e) => log::error!("could not open the settings window: {e:#}"),
    }
}

struct SettingsView;

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                TitleBar::new().child(
                    div()
                        .flex_1()
                        .text_center()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Settings"),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Settings::new("settings")
                        .sidebar_width(px(190.))
                        .pages(pages(cx)),
                ),
            )
    }
}

// ---------------------------------------------------------------------------
// Getters and setters over the global settings
// ---------------------------------------------------------------------------

fn get<T: 'static>(f: impl Fn(&TtsSettings) -> T + 'static) -> impl Fn(&App) -> T + 'static {
    move |cx| f(&cx.global::<Tts>().settings)
}

fn set<T: 'static>(f: impl Fn(&mut TtsSettings, T) + 'static) -> impl Fn(T, &mut App) + 'static {
    move |value, cx| state::update_settings(cx, |s| f(s, value))
}

fn options<T: Copy>(
    all: &[T],
    key: impl Fn(T) -> &'static str,
    label: impl Fn(T) -> &'static str,
) -> Vec<(SharedString, SharedString)> {
    all.iter()
        .map(|&v| (key(v).into(), label(v).into()))
        .collect()
}

fn angle_key(v: AngleBrackets) -> &'static str {
    match v {
        AngleBrackets::Smart => "smart",
        AngleBrackets::Literal => "literal",
        AngleBrackets::StripTags => "strip_tags",
        AngleBrackets::Silent => "silent",
    }
}

fn url_key(v: UrlMode) -> &'static str {
    match v {
        UrlMode::Domain => "domain",
        UrlMode::Full => "full",
        UrlMode::Skip => "skip",
    }
}

fn appearance_key(v: Appearance) -> &'static str {
    match v {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

fn when_idle_key(v: WhenIdle) -> &'static str {
    match v {
        WhenIdle::Stay => "stay",
        WhenIdle::Behind => "behind",
        WhenIdle::Hide => "hide",
    }
}

fn from_key<T: Copy>(all: &[T], key: impl Fn(T) -> &'static str, wanted: &str) -> Option<T> {
    all.iter().copied().find(|&v| key(v) == wanted)
}

/// A text field that applies its value on Enter or when it loses focus —
/// not on every keystroke. Shortcuts must not be registered half-typed.
fn committed_input(
    key: impl Into<SharedString>,
    placeholder: &'static str,
    value: impl Fn(&App) -> SharedString + 'static,
    set_value: impl Fn(SharedString, &mut App) + 'static,
) -> SettingField<SharedString> {
    struct State {
        input: Entity<InputState>,
        committed: SharedString,
        _subscription: Subscription,
    }

    let key: SharedString = key.into();
    let set_value = std::rc::Rc::new(set_value);
    SettingField::render(move |options, window, cx| {
        let current = value(cx);
        let state = window.use_keyed_state(key.clone(), cx, {
            let current = current.clone();
            let set_value = set_value.clone();
            move |window, cx| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(current.clone())
                        .placeholder(placeholder)
                });
                let _subscription = cx.subscribe(
                    &input,
                    move |state: &mut State, input, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                            let text: SharedString =
                                input.read(cx).value().trim().to_string().into();
                            if text != state.committed {
                                state.committed = text.clone();
                                set_value(text, cx);
                            }
                        }
                    },
                );
                State {
                    input,
                    committed: current,
                    _subscription,
                }
            }
        });
        // Follow changes made elsewhere (reset, hand-edited file).
        state.update(cx, |state, cx| {
            if state.committed != current {
                state.committed = current.clone();
                state.input.update(cx, |input, cx| {
                    input.set_value(current.clone(), window, cx);
                });
            }
        });
        let input = state.read(cx).input.clone();
        Input::new(&input).with_size(options.size()).w_48()
    })
}

/// A number field that belongs to `key`.
///
/// The toolkit's own (`SettingField::number_input`) remembers what it edits
/// by its position on the page, which is not enough where the same position
/// shows another role a moment later: it would go on writing to the first.
fn keyed_number(
    key: impl Into<SharedString>,
    range: NumberFieldOptions,
    value: impl Fn(&App) -> f64 + 'static,
    set_value: impl Fn(f64, &mut App) + 'static,
) -> SettingField<SharedString> {
    struct State {
        input: Entity<InputState>,
        known: f64,
        _subscription: Subscription,
    }

    let key: SharedString = key.into();
    let set_value = std::rc::Rc::new(set_value);
    SettingField::render(move |options, window, cx| {
        let current = value(cx);
        let state = window.use_keyed_state(key.clone(), cx, {
            let set_value = set_value.clone();
            let (min, max, step) = (range.min, range.max, range.step);
            move |window, cx| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(current.to_string())
                        .step(step)
                        .min(min)
                        .max(max)
                });
                let _subscription = cx.subscribe(
                    &input,
                    move |state: &mut State, input, event: &InputEvent, cx| {
                        if !matches!(event, InputEvent::Change) {
                            return;
                        }
                        // Half-typed numbers are left alone until they parse.
                        let typed = input.read(cx).value().parse::<f64>();
                        if let Ok(typed) = typed.map(|v| v.clamp(min, max)) {
                            if typed != state.known {
                                state.known = typed;
                                set_value(typed, cx);
                            }
                        }
                    },
                );
                State {
                    input,
                    known: current,
                    _subscription,
                }
            }
        });
        // Follow changes made elsewhere (reset, hand-edited file).
        state.update(cx, |state, cx| {
            if state.known != current {
                state.known = current;
                state.input.update(cx, |input, cx| {
                    input.set_value(current.to_string(), window, cx);
                });
            }
        });
        let input = state.read(cx).input.clone();
        NumberInput::new(&input).with_size(options.size()).w_32()
    })
}

/// One entry of the voice list.
#[derive(Clone)]
struct VoiceChoice {
    id: SharedString,
    label: SharedString,
}

impl SelectItem for VoiceChoice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }
}

/// A voice picker with a search box: systems ship with a hundred voices or
/// more, far too many to scroll through.
fn voice_select(
    key: impl Into<SharedString>,
    default_label: &'static str,
    value: impl Fn(&App) -> SharedString + 'static,
    set_value: impl Fn(SharedString, &mut App) + 'static,
) -> SettingField<SharedString> {
    type Voices = SearchableVec<VoiceChoice>;
    struct State {
        select: Entity<SelectState<Voices>>,
        /// Which list of voices the select currently holds.
        listed: Vec<SharedString>,
        selected: SharedString,
        _subscription: Subscription,
    }

    let key: SharedString = key.into();
    let set_value = std::rc::Rc::new(set_value);
    SettingField::render(move |options, window, cx| {
        let current = value(cx);
        let mut choices = vec![VoiceChoice {
            id: "".into(),
            label: default_label.into(),
        }];
        choices.extend(cx.global::<Tts>().voices.iter().map(|v| VoiceChoice {
            id: v.id.clone().into(),
            label: v.label().into(),
        }));
        let ids: Vec<SharedString> = choices.iter().map(|c| c.id.clone()).collect();

        let state = window.use_keyed_state(key.clone(), cx, {
            let set_value = set_value.clone();
            let current = current.clone();
            move |window, cx| {
                let select = cx.new(|cx| {
                    SelectState::new(Voices::new(Vec::<VoiceChoice>::new()), None, window, cx)
                        .searchable(true)
                });
                let _subscription = cx.subscribe(
                    &select,
                    move |state: &mut State, _, event: &SelectEvent<Voices>, cx| {
                        let SelectEvent::Confirm(chosen) = event;
                        let chosen = chosen.clone().unwrap_or_default();
                        if chosen != state.selected {
                            state.selected = chosen.clone();
                            set_value(chosen, cx);
                        }
                    },
                );
                State {
                    select,
                    listed: Vec::new(),
                    selected: current,
                    _subscription,
                }
            }
        });
        // Follow the voice list (it changes with the engine and arrives a
        // moment after start-up) and changes made elsewhere.
        state.update(cx, |state, cx| {
            let relisted = state.listed != ids;
            if relisted {
                state.listed = ids.clone();
                state.select.update(cx, |select, cx| {
                    select.set_items(Voices::new(choices), window, cx);
                });
            }
            if relisted || state.selected != current {
                state.selected = current.clone();
                state.select.update(cx, |select, cx| {
                    select.set_selected_value(&current, window, cx);
                });
            }
        });
        let select = state.read(cx).select.clone();
        Select::new(&select)
            .with_size(options.size())
            .placeholder(default_label)
            .search_placeholder("Search voices…")
            .menu_width(px(320.))
            .w(px(240.))
    })
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

/// The most used things first: the first page is all most people need, and
/// every page after it is more specialised than the one before.
fn pages(cx: &App) -> Vec<SettingPage> {
    vec![
        essentials_page(cx),
        reading_page(cx),
        roles_page(cx),
        shortcuts_page(cx),
        general_page(cx),
    ]
}

fn milliseconds(
    max: f64,
    read: fn(&TtsSettings) -> u32,
    write: fn(&mut TtsSettings, u32),
    default: u32,
) -> SettingField<f64> {
    SettingField::number_input(
        NumberFieldOptions {
            min: 0.0,
            max,
            step: 10.0,
        },
        get(move |s| read(s) as f64),
        set(move |s, v: f64| write(s, v.max(0.0) as u32)),
    )
    .default_value(default as f64)
}

/// Voice, speed, pauses and the shortcut: enough to dial it in.
fn essentials_page(cx: &App) -> SettingPage {
    let registry = &cx.global::<Tts>().registry;
    let mut voice = SettingGroup::new().title("Speech");
    if registry.is_empty() {
        voice = voice.description(bbtts_core::EngineRegistry::missing_engine_help());
    }
    // Only a question worth asking if there is a choice.
    if registry.engines().len() > 1 {
        voice = voice.item(
            SettingItem::new("Engine", engine_field(cx))
                .description("The program on this computer that produces the speech."),
        );
    }
    voice = voice.item(SettingItem::new(
        "Voice",
        voice_select(
            "voice-main",
            "Engine default",
            get(|s| s.voice.clone().into()),
            set(|s, v: SharedString| s.voice = v.to_string()),
        ),
    ));
    let engine = registry.resolve(&cx.global::<Tts>().settings.engine);
    if let Some(dir) = engine.and_then(|e| e.voices_dir()) {
        voice = voice.item(more_voices(dir));
    }
    voice = voice
        .item(
            SettingItem::new(
                "Speed",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: MIN_RATE as f64,
                        max: MAX_RATE as f64,
                        step: RATE_STEP as f64,
                    },
                    get(|s| (s.rate as f64 * 100.0).round() / 100.0),
                    set(|s, v: f64| s.rate = v as f32),
                )
                .default_value(1.0),
            )
            .description("Same as the turtle and the rabbit."),
        )
        .item(SettingItem::new(
            "Volume (%)",
            SettingField::number_input(
                NumberFieldOptions {
                    min: 0.0,
                    max: 100.0,
                    step: 5.0,
                },
                get(|s| (s.volume as f64 * 100.0).round()),
                set(|s, v: f64| s.volume = (v / 100.0) as f32),
            )
            .default_value(100.0),
        ))
        .item(SettingItem::new(
            "Try it",
            SettingField::render(|options, _, _| {
                Button::new("preview-voice")
                    .outline()
                    .with_size(options.size())
                    .icon(Icon::new(IconName::Play))
                    .label("Play sample")
                    .on_click(|_, _, cx| state::preview_voice(cx))
            }),
        ));

    let defaults = TtsSettings::default();
    SettingPage::new("Essentials")
        .icon(Icon::new(IconName::AudioLines))
        .group(voice)
        .group(
            SettingGroup::new()
                .title("Pauses")
                .item(SettingItem::new(
                    "Between sentences (ms)",
                    milliseconds(
                        2000.0,
                        |s| s.sentence_pause_ms,
                        |s, v| s.sentence_pause_ms = v,
                        defaults.sentence_pause_ms,
                    ),
                ))
                .item(
                    SettingItem::new(
                        "Between paragraphs (ms)",
                        milliseconds(
                            5000.0,
                            |s| s.paragraph_pause_ms,
                            |s, v| s.paragraph_pause_ms = v,
                            defaults.paragraph_pause_ms,
                        ),
                    )
                    .description("Headings pause a little longer, list items a little shorter."),
                ),
        )
        .group(
            SettingGroup::new()
                .title("Read the selected text")
                .items(hotkey_problems(cx))
                .item(
                    SettingItem::new("Shortcut", shortcut_field(Do::SpeakSelection)).description(
                        "Works in every application. Press it again to stop. More under Shortcuts.",
                    ),
                ),
        )
}

/// The way to the folder that new voices go into.
fn more_voices(dir: PathBuf) -> SettingItem {
    let description = format!(
        "Put voice files into {}. They are in the list above when you come back here.",
        dir.display()
    );
    SettingItem::new(
        "More voices",
        SettingField::render(move |options, _, _| {
            let dir = dir.clone();
            Button::new("open-voices-folder")
                .outline()
                .with_size(options.size())
                .label("Open folder")
                .on_click(move |_, _, cx| {
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        log::warn!("could not create {}: {e}", dir.display());
                    }
                    cx.open_with_system(&dir);
                })
        }),
    )
    .description(description)
}

fn engine_field(cx: &App) -> SettingField<SharedString> {
    let engines = cx.global::<Tts>().registry.engines();
    let automatic = match engines.first() {
        Some(first) => format!("Automatic ({})", first.name()).into(),
        None => "Automatic".into(),
    };
    let mut choices: Vec<(SharedString, SharedString)> = vec![("auto".into(), automatic)];
    choices.extend(
        engines
            .iter()
            .map(|e| (e.id().to_string().into(), e.name().to_string().into())),
    );
    SettingField::dropdown(
        choices,
        get(|s| s.engine.clone().into()),
        set(|s, v: SharedString| s.engine = v.to_string()),
    )
    .default_value("auto")
}

fn code_key(v: CodeReading) -> &'static str {
    match v {
        CodeReading::Everything => "everything",
        CodeReading::WithoutComments => "without_comments",
        CodeReading::OnlyComments => "only_comments",
        CodeReading::Nothing => "nothing",
    }
}

fn reading_page(cx: &App) -> SettingPage {
    let mut interpreters: Vec<(SharedString, SharedString)> = options(
        &InterpreterKind::ALL,
        InterpreterKind::key,
        InterpreterKind::label,
    );
    interpreters.extend(
        cx.global::<Tts>()
            .settings
            .interpreters
            .iter()
            .map(|p| (p.id.clone().into(), format!("{} (plugin)", p.name()).into())),
    );
    SettingPage::new("What is read")
        .icon(Icon::new(IconName::FileText))
        .group(
            SettingGroup::new()
                .title("Content")
                .item(
                    SettingItem::new(
                        "Code",
                        SettingField::dropdown(
                            options(&CodeReading::ALL, code_key, CodeReading::label),
                            get(|s| code_key(s.code_reading()).into()),
                            set(|s, v: SharedString| {
                                if let Some(k) = from_key(&CodeReading::ALL, code_key, &v) {
                                    s.set_code_reading(k);
                                }
                            }),
                        )
                        .default_value(code_key(CodeReading::Everything)),
                    )
                    .description("Comments are read without their #, // or /* */."),
                )
                .item(SettingItem::new(
                    "Links",
                    SettingField::dropdown(
                        options(&UrlMode::ALL, url_key, UrlMode::label),
                        get(|s| url_key(s.urls).into()),
                        set(|s, v: SharedString| {
                            if let Some(k) = from_key(&UrlMode::ALL, url_key, &v) {
                                s.urls = k;
                            }
                        }),
                    )
                    .default_value("domain"),
                ))
                .item(SettingItem::new(
                    "Tables",
                    SettingField::dropdown(
                        options(&TableOrder::ALL, TableOrder::key, TableOrder::label),
                        get(|s| s.tables.key().into()),
                        set(|s, v: SharedString| {
                            if let Some(k) = from_key(&TableOrder::ALL, TableOrder::key, &v) {
                                s.tables = k;
                            }
                        }),
                    )
                    .default_value("rows"),
                )),
        )
        .group(
            SettingGroup::new()
                .title("Interpretation")
                .item(
                    SettingItem::new(
                        "Read text as",
                        SettingField::dropdown(
                            interpreters,
                            get(|s| s.interpreter.clone().into()),
                            set(|s, v: SharedString| s.interpreter = v.to_string()),
                        )
                        .default_value("auto"),
                    )
                    .description(
                        "Auto-detect recognises Markdown and source code. Choose one if it \
                         guesses wrong.",
                    ),
                )
                .item(
                    SettingItem::new(
                        "Use rich text formatting",
                        SettingField::switch(
                            get(|s| s.rich_text),
                            set(|s, v: bool| s.rich_text = v),
                        )
                        .default_value(true),
                    )
                    .description(
                        "Keep the headings, lists and tables of text copied from a browser or \
                         word processor.",
                    ),
                )
                .item(
                    SettingItem::new(
                        "Angle brackets < >",
                        SettingField::dropdown(
                            options(&AngleBrackets::ALL, angle_key, AngleBrackets::label),
                            get(|s| angle_key(s.angle_brackets).into()),
                            set(|s, v: SharedString| {
                                if let Some(k) = from_key(&AngleBrackets::ALL, angle_key, &v) {
                                    s.angle_brackets = k;
                                }
                            }),
                        )
                        .default_value("smart"),
                    )
                    .description(
                        "Smart: \"a < b\" is \"a less than b\", \"<div>\" is \"div tag\", \
                         \"Vec<String>\" is \"Vec of String\".",
                    ),
                ),
        )
}

/// A text setting of a role ("say before each", "say when a run ends", ...).
fn role_text(
    role: &Role,
    name: &'static str,
    placeholder: &'static str,
    read: fn(&RoleStyle) -> &String,
    write: fn(&mut RoleOverride, String),
) -> SettingField<SharedString> {
    let (r1, r2) = (role.clone(), role.clone());
    committed_input(
        format!("role-{name}-{role}"),
        placeholder,
        get(move |s| read(&s.roles.get(&r1)).clone().into()),
        set(move |s, v: SharedString| write(s.roles.entry(&r2), v.to_string())),
    )
}

/// The role whose settings are on display.
struct EditedRole(Role);

impl Global for EditedRole {}

fn edited_role(cx: &App) -> Role {
    cx.try_global::<EditedRole>()
        .map(|r| r.0.clone())
        .unwrap_or_else(Role::heading)
}

fn edit_role(role: Role, cx: &mut App) {
    cx.set_global(EditedRole(role));
    cx.refresh_windows();
}

/// How the role sounds, and what is said around it.
fn role_groups(role: Role, changed: bool) -> [SettingGroup; 2] {
    let number = |min: f64, max: f64, step: f64| NumberFieldOptions { min, max, step };
    let mut sound = SettingGroup::new().title(role.label());
    if role.as_str() != role.root() {
        let parent = Role::new(role.as_str().rsplit_once('.').map(|(p, _)| p).unwrap_or(""));
        sound = sound.description(format!(
            "What is not set here is taken from {}.",
            parent.label().to_lowercase()
        ));
    }
    let (r, w) = (role.clone(), role.clone());
    sound = sound.item(SettingItem::new(
        "Read aloud",
        SettingField::switch(
            get(move |s| !s.roles.get(&r).skip),
            set(move |s, v: bool| s.roles.entry(&w).skip = Some(!v)),
        )
        .default_value(true),
    ));
    let (r, w) = (role.clone(), role.clone());
    sound = sound.item(SettingItem::new(
        "Voice",
        voice_select(
            format!("voice-{role}"),
            "Same as main voice",
            get(move |s| s.roles.get(&r).voice.clone().into()),
            set(move |s, v: SharedString| s.roles.entry(&w).voice = Some(v.to_string())),
        ),
    ));
    let (r, w) = (role.clone(), role.clone());
    sound = sound.item(
        SettingItem::new(
            "Speed",
            keyed_number(
                format!("rate-{role}"),
                number(0.5, 2.0, 0.05),
                get(move |s| (s.roles.get(&r).rate as f64 * 100.0).round() / 100.0),
                set(move |s, v: f64| s.roles.entry(&w).rate = Some(v as f32)),
            ),
        )
        .description("Relative to the main speed."),
    );
    let (r, w) = (role.clone(), role.clone());
    sound = sound.item(
        SettingItem::new(
            "Pitch",
            keyed_number(
                format!("pitch-{role}"),
                number(0.5, 2.0, 0.05),
                get(move |s| (s.roles.get(&r).pitch as f64 * 100.0).round() / 100.0),
                set(move |s, v: f64| s.roles.entry(&w).pitch = Some(v as f32)),
            ),
        )
        .description("Not every engine supports it."),
    );
    let (r, w) = (role.clone(), role.clone());
    sound = sound.item(SettingItem::new(
        "Pause after (ms)",
        keyed_number(
            format!("pause-{role}"),
            number(0.0, 5000.0, 20.0),
            get(move |s| s.roles.get(&r).pause_after_ms as f64),
            set(move |s, v: f64| s.roles.entry(&w).pause_after_ms = Some(v.max(0.0) as u32)),
        ),
    ));

    if changed {
        let role = role.clone();
        sound = sound.item(SettingItem::new(
            "Back to normal",
            SettingField::render(move |options, _, _| {
                let role = role.clone();
                Button::new("reset-role")
                    .outline()
                    .with_size(options.size())
                    .label("Reset")
                    .on_click(move |_, _, cx| {
                        state::update_settings(cx, |s| s.roles.reset(&role));
                    })
            }),
        ));
    }

    let cues = SettingGroup::new()
        .title("Spoken cues")
        .description("Words to say around it, such as \"List\", \"Point\" and \"End of list\".")
        .item(SettingItem::new(
            "Before each",
            role_text(
                &role,
                "announce",
                "nothing",
                |s| &s.announce,
                |o, v| o.announce = Some(v),
            ),
        ))
        .item(SettingItem::new(
            "After each",
            role_text(
                &role,
                "announce-after",
                "nothing",
                |s| &s.announce_after,
                |o, v| o.announce_after = Some(v),
            ),
        ))
        .item(SettingItem::new(
            "Before the first in a row",
            role_text(
                &role,
                "open",
                "nothing",
                |s| &s.open,
                |o, v| o.open = Some(v),
            ),
        ))
        .item(SettingItem::new(
            "After the last in a row",
            role_text(
                &role,
                "close",
                "nothing",
                |s| &s.close,
                |o, v| o.close = Some(v),
            ),
        ));
    [sound, cues]
}

/// One role at a time: all of them at once would be some eighty fields.
fn roles_page(cx: &App) -> SettingPage {
    let role = edited_role(cx);
    let roles = &cx.global::<Tts>().settings.roles;
    let changed = roles.is_set(&role);
    let mut names = roles.names();
    if !names.contains(&role) {
        names.push(role.clone());
    }
    let choices: Vec<(SharedString, SharedString)> = names
        .iter()
        .map(|r| (r.to_string().into(), r.label().into()))
        .collect();
    SettingPage::new("Voices by role")
        .icon(Icon::new(IconName::Users))
        .description("Make headings, quotes, code, lists or tables sound different.")
        .resettable(false)
        .group(SettingGroup::new().item(SettingItem::new(
            "Settings for",
            SettingField::scrollable_dropdown(
                choices,
                |cx| edited_role(cx).to_string().into(),
                |name: SharedString, cx| edit_role(Role::new(&name), cx),
            ),
        )))
        .groups(role_groups(role, changed))
        .group(
            SettingGroup::new().title("Add a role").item(
                SettingItem::new(
                    "Role",
                    committed_input(
                        "add-role",
                        "for example code.python",
                        |_| SharedString::default(),
                        |name: SharedString, cx: &mut App| {
                            if !name.trim().is_empty() {
                                let role = Role::new(&name);
                                state::update_settings(cx, |s| {
                                    s.roles.entry(&role);
                                });
                                edit_role(role, cx);
                            }
                        },
                    ),
                )
                .description(
                    "code.python is code in a Python block, heading.1 a top-level heading, \
                     table.header a column heading. Press Enter to add it.",
                ),
            ),
        )
}

/// Shortcuts that could not be registered, as items to put above the fields.
fn hotkey_problems(cx: &App) -> Vec<SettingItem> {
    cx.global::<Tts>()
        .hotkey_problems
        .iter()
        .map(|problem| {
            let problem: SharedString = problem.clone().into();
            SettingItem::render(move |_, _, cx| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(problem.clone())
            })
        })
        .collect()
}

fn shortcut_field(action: Do) -> SettingField<SharedString> {
    fn slot(s: &mut bbtts_core::settings::Shortcuts, action: Do) -> &mut String {
        match action {
            Do::SpeakSelection => &mut s.speak_selection,
            Do::Toggle => &mut s.toggle,
            Do::SpeakClipboard => &mut s.speak_clipboard,
            Do::PauseResume => &mut s.pause_resume,
            Do::Stop => &mut s.stop,
            Do::Previous => &mut s.previous,
            Do::Next => &mut s.next,
            Do::Slower => &mut s.slower,
            Do::Faster => &mut s.faster,
        }
    }
    committed_input(
        format!("shortcut-{action:?}"),
        "none",
        move |cx| {
            let mut shortcuts = cx.global::<Tts>().settings.shortcuts.clone();
            slot(&mut shortcuts, action).clone().into()
        },
        set(move |s, v: SharedString| *slot(&mut s.shortcuts, action) = v.to_string()),
    )
}

fn shortcuts_page(cx: &App) -> SettingPage {
    SettingPage::new("Shortcuts")
        .icon(Icon::new(IconName::Keyboard))
        .group(
            SettingGroup::new()
                .title("Global shortcuts")
                .description(
                    "These work in every application. Write them like Ctrl+Alt+S or Alt+F9 and \
                     press Enter; leave a field empty for no shortcut.",
                )
                .items(hotkey_problems(cx))
                .items(
                    Do::ALL.map(|action| SettingItem::new(action.label(), shortcut_field(action))),
                ),
        )
}

fn general_page(cx: &App) -> SettingPage {
    let path = cx.global::<Tts>().settings_path.clone();
    let path_label: SharedString = path.display().to_string().into();
    let mut window = SettingGroup::new().title("Window");
    if !bbtts_platform::window::is_supported() {
        window = window.description(
            "Your desktop does not let applications place their own windows, so only the \
             appearance has an effect here. Use the desktop's window rules instead.",
        );
    }
    SettingPage::new("General")
        .icon(Icon::new(IconName::Settings))
        .group(
            window
                .item(SettingItem::new(
                    "Appearance",
                    SettingField::dropdown(
                        options(&Appearance::ALL, appearance_key, Appearance::label),
                        get(|s| appearance_key(s.appearance).into()),
                        set(|s, v: SharedString| {
                            if let Some(k) = from_key(&Appearance::ALL, appearance_key, &v) {
                                s.appearance = k;
                            }
                        }),
                    )
                    .default_value("system"),
                ))
                .item(
                    SettingItem::new(
                        "Keep on top",
                        SettingField::switch(
                            get(|s| s.always_on_top),
                            set(|s, v: bool| s.always_on_top = v),
                        )
                        .default_value(true),
                    )
                    .description("Keep the controls above other windows."),
                )
                .item(
                    SettingItem::new(
                        "Show on all desktops",
                        SettingField::switch(
                            get(|s| s.all_desktops),
                            set(|s, v: bool| s.all_desktops = v),
                        )
                        .default_value(true),
                    )
                    .description("The controls follow you from one virtual desktop to the next."),
                )
                .item(
                    SettingItem::new(
                        "When nothing is being read",
                        SettingField::dropdown(
                            options(&WhenIdle::ALL, when_idle_key, WhenIdle::label),
                            get(|s| when_idle_key(s.when_idle).into()),
                            set(|s, v: SharedString| {
                                if let Some(k) = from_key(&WhenIdle::ALL, when_idle_key, &v) {
                                    s.when_idle = k;
                                }
                            }),
                        )
                        .default_value("stay"),
                    )
                    .description(
                        "The controls come back by themselves when reading starts, and stay \
                         while it is paused.",
                    ),
                ),
        )
        .group(
            SettingGroup::new()
                .title("Advanced")
                .description(
                    "Pronunciation rules, plugins and additional speech engines are set up in the \
                     settings file.",
                )
                .item(
                    SettingItem::new(
                        "Settings file",
                        SettingField::render(move |options, _, _| {
                            let path = path.clone();
                            Button::new("open-settings-file")
                                .outline()
                                .with_size(options.size())
                                .label("Open file")
                                .on_click(move |_, _, cx| {
                                    // Make sure there is a file to open.
                                    if !path.exists() {
                                        let _ = cx.global::<Tts>().settings.save(&path);
                                    }
                                    cx.open_with_system(&path);
                                })
                        }),
                    )
                    .description(path_label),
                ),
        )
}
