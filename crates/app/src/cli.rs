//! Command line interface.

use crate::{gui, headless};
use anyhow::{bail, Context, Result};
use bbtts_core::text::Input;
use bbtts_core::Settings;
use bbtts_platform::ipc::{self, Request};
use clap::{Args, Parser, Subcommand};
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "better-basic-tts",
    version,
    about = "A simple, local text-to-speech controller.",
    long_about = "A simple, local text-to-speech controller.\n\n\
        Run without arguments to open the control panel. The subcommands talk to the \
        running panel, so they can be bound to keys in your desktop's shortcut settings."
)]
struct Cli {
    /// Use this settings file instead of the default one.
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Read text aloud (from arguments, a file, or standard input).
    Speak(SpeakArgs),
    /// Read the text that is currently selected, or stop if reading.
    SpeakSelection,
    /// One key for everything: read the selected text; if reading, pause;
    /// if paused, resume.
    Toggle,
    /// Read the text on the clipboard.
    SpeakClipboard,
    /// Pause or resume.
    Pause,
    /// Stop reading.
    Stop,
    /// Go back one sentence.
    Previous,
    /// Skip to the next sentence.
    Next,
    /// Read slower.
    Slower,
    /// Read faster.
    Faster,
    /// Bring the control panel to the front.
    Show,
    /// List the voices of an engine.
    Voices {
        /// Engine id (see `engines`); defaults to the configured engine.
        #[arg(long)]
        engine: Option<String>,
    },
    /// List the speech engines found on this computer.
    Engines,
    /// Show how text would be split and spoken, without speaking it.
    Explain(TextSource),
    /// Print how the native macOS speech API behaves (diagnostics).
    #[command(hide = true)]
    ProbeSpeech,
    /// Measure how fast the speech engine is compared to playback.
    ///
    /// If reading pauses between sentences, this tells whether the engine
    /// is the reason. Uses the given text (or `--file`, `--file -` for
    /// standard input), or a built-in sample.
    Benchmark(TextSource),
}

#[derive(Args)]
struct TextSource {
    /// The text. Without it (and without --file) standard input is read.
    text: Vec<String>,
    /// Read the text from this file ("-" for standard input). Files ending
    /// in .html or .htm are read as HTML.
    #[arg(short, long, value_name = "FILE")]
    file: Option<PathBuf>,
    /// The text is HTML (rich text): headings, lists and tables are kept.
    #[arg(long)]
    html: bool,
    /// Use what is on the clipboard, with its HTML flavour if it has one.
    #[arg(long, conflicts_with_all = ["text", "file", "html"])]
    clipboard: bool,
}

#[derive(Args)]
struct SpeakArgs {
    #[command(flatten)]
    source: TextSource,
    /// Write a WAV file instead of playing.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Speak from this terminal and wait, without opening the control panel.
    #[arg(long)]
    no_gui: bool,
    /// Voice id (see `voices`).
    #[arg(long)]
    voice: Option<String>,
    /// Speed multiplier, 1.0 is normal.
    #[arg(long)]
    rate: Option<f32>,
    /// Engine id (see `engines`).
    #[arg(long)]
    engine: Option<String>,
}

impl TextSource {
    /// No text and no file were given on the command line.
    fn is_absent(&self) -> bool {
        self.file.is_none() && self.text.is_empty() && !self.clipboard
    }

    fn read(&self) -> Result<Input> {
        if self.clipboard {
            let clip = bbtts_platform::selection::clipboard()?;
            return Ok(Input::rich(clip.text, clip.html.unwrap_or_default()));
        }
        let is_html_file = self.file.as_ref().is_some_and(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
        });
        let text = self.read_text()?;
        Ok(if self.html || is_html_file {
            Input::rich("", text)
        } else {
            Input::plain(text)
        })
    }

    fn read_text(&self) -> Result<String> {
        if let Some(path) = &self.file {
            if path.as_os_str() == "-" {
                return read_stdin();
            }
            return std::fs::read_to_string(path)
                .with_context(|| format!("could not read {}", path.display()));
        }
        if !self.text.is_empty() {
            return Ok(self.text.join(" "));
        }
        if std::io::stdin().is_terminal() {
            bail!("no text given (pass it as an argument, with --file, or pipe it in)");
        }
        read_stdin()
    }
}

fn read_stdin() -> Result<String> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .context("could not read standard input")?;
    Ok(text)
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn load_settings(path: &std::path::Path) -> Settings {
    Settings::load(path).unwrap_or_else(|e| {
        eprintln!("warning: {e:#}; using default settings");
        Settings::default()
    })
}

/// Run headless work so that every engine can function: on macOS the native
/// voice needs the main thread to keep servicing its event loop.
fn with_main_loop<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    bbtts_core::engine::run_with_main_loop(work)
}

fn dispatch(cli: Cli) -> Result<()> {
    let settings_path = cli.config.unwrap_or_else(Settings::default_path);
    let Some(command) = cli.command else {
        // Plain start: one panel is enough.
        if ipc::send(&Request::Show)? {
            return Ok(());
        }
        return gui::run(settings_path, None);
    };

    // Requests that start the panel if it is not running yet.
    let starting = |request: Request| -> Result<()> {
        if ipc::send(&request)? {
            Ok(())
        } else {
            gui::run(settings_path.clone(), Some(request))
        }
    };
    // Requests that only make sense while it is running.
    let running = |request: Request| -> Result<()> {
        if ipc::send(&request)? {
            Ok(())
        } else {
            bail!("Better Basic TTS is not running")
        }
    };

    match command {
        Command::Speak(args) => {
            let headless = args.output.is_some() || args.no_gui;
            if !headless && args.voice.is_none() && args.rate.is_none() && args.engine.is_none() {
                if args.source.clipboard {
                    return starting(Request::SpeakClipboard);
                }
                return starting(match args.source.read()? {
                    Input {
                        html: Some(html), ..
                    } => Request::SpeakHtml(html),
                    Input { text, .. } => Request::Speak(text),
                });
            }
            let text = args.source.read()?;
            let mut settings = load_settings(&settings_path);
            if let Some(engine) = args.engine {
                settings.engine = engine;
            }
            if let Some(voice) = args.voice {
                settings.voice = voice;
            }
            if let Some(rate) = args.rate {
                settings.rate = rate;
            }
            settings.normalize();
            with_main_loop(move || match args.output {
                Some(path) => headless::render_to_file(&settings, &text, &path),
                None => headless::speak_and_wait(&settings, &text),
            })
        }
        Command::SpeakSelection => starting(Request::SpeakSelection),
        Command::Toggle => starting(Request::Toggle),
        Command::SpeakClipboard => starting(Request::SpeakClipboard),
        Command::Show => starting(Request::Show),
        Command::Pause => running(Request::PauseResume),
        Command::Stop => running(Request::Stop),
        Command::Previous => running(Request::Previous),
        Command::Next => running(Request::Next),
        Command::Slower => running(Request::Slower),
        Command::Faster => running(Request::Faster),
        Command::Voices { engine } => {
            let mut settings = load_settings(&settings_path);
            if let Some(engine) = engine {
                settings.engine = engine;
            }
            with_main_loop(move || headless::list_voices(&settings))
        }
        Command::Engines => {
            let settings = load_settings(&settings_path);
            with_main_loop(move || headless::list_engines(&settings))
        }
        Command::ProbeSpeech => {
            with_main_loop(bbtts_core::engine::probe_native_speech);
            Ok(())
        }
        Command::Benchmark(source) => {
            let settings = load_settings(&settings_path);
            let text = if source.is_absent() {
                Input::plain(headless::BENCHMARK_SAMPLE)
            } else {
                source.read()?
            };
            with_main_loop(move || headless::benchmark(&settings, &text))
        }
        Command::Explain(source) => {
            let settings = load_settings(&settings_path);
            headless::explain(&settings, &source.read()?);
            Ok(())
        }
    }
}
