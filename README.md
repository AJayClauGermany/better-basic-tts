# Better Basic TTS

A small, local, cross-platform text-to-speech controller modelled on the classic
macOS speech panel: **slower · back · play/pause · stop · forward · faster**, and
nothing else you have to learn.

![The control panel, dark](docs/screenshots/panel-dark.png)

![The control panel, light](docs/screenshots/panel-light.png)

- **Local only.** Speech is produced on your machine by the voices that ship with
  the operating system (or any local engine you plug in). Nothing is sent anywhere.
- **Same controls everywhere.** The app synthesises audio sentence by sentence and
  plays it itself, so pause, skip and speed behave identically on macOS, Windows and
  Linux, whatever engine is behind them.
- **Text is treated as text.** Angle brackets, `[[embedded commands]]`, escape
  sequences and invisible characters can never switch voices, run markup or get
  silently dropped. `Vec<String>` is read as "Vec of String", `a < b` as "a less
  than b", `<script>` as "script tag".
- **You keep your place.** A line under the buttons shows how far along the text you
  are. Drag the dot to go somewhere else.
- **Light.** Everything runs on the CPU, the window on any GPU (integrated is plenty).
  When nothing is being read, it sleeps.
- **Global shortcut.** Select text anywhere, press a key, hear it.
- **Customisable when you want it.** Headings, quotes, code (per language), list items
  and tables can each have their own voice, speed, pitch, pause or spoken
  announcement; tables can be read column by column; and small
  [plugins](contrib/interpreters/README.md) can change how any text is interpreted
  without recompiling.

Written in Rust with [GPUI](https://www.gpui.rs/) and [GPUI Kit](https://gpui-kit.com).

## Status

Early but working.

| Platform | State |
|----------|-------|
| Linux (X11) | developed and exercised end to end: panel, mouse and keyboard, global shortcut, remote control, settings, eSpeak NG and KittenTTS voices |
| macOS, Windows | built, unit-tested and smoke-tested in CI (including synthesising speech with the system voices to a file); the window, global shortcut and selection capture have **not yet been used by a person** |
| Linux (Wayland) | in use on KDE Plasma, with keys assigned in System Settings; other desktops should work with the CLI commands bound to keys, untested |
| NixOS | in use, from the [flake](#nixos-and-nix), on KDE Plasma |

See [Known limitations](#known-limitations).

## Installing

### NixOS and Nix

Try it without installing anything — this one includes a natural-sounding voice
([Piper](https://github.com/OHF-Voice/piper1-gpl), on the CPU):

```bash
nix run github:AJayClauGermany/better-basic-tts#with-piper
```

| Package | Voice |
|---------|-------|
| `with-piper` | Piper with one English voice, and eSpeak NG; 1.3 GB on disk |
| `with-kitten` | [KittenTTS](https://github.com/KittenML/KittenTTS) with its eight English voices, and eSpeak NG; 1.5 GB on disk |
| `with-all` | all of the above, to compare or switch between; 1.6 GB on disk |
| `default` | eSpeak NG only: robotic, but instant; 0.5 GB on disk, mostly libraries other programs use too |

If Nix says that flakes are an experimental feature, add
`--extra-experimental-features 'nix-command flakes'` after `nix`.

There is no binary cache for the app itself, so the first run compiles it, which takes
a while. Installing it touches two or three files of your configuration:

```nix
# flake.nix: where it comes from, and handing `inputs` on to the other files
{
  inputs.better-basic-tts.url = "github:AJayClauGermany/better-basic-tts";

  outputs = { nixpkgs, ... }@inputs: {
    nixosConfigurations.my-computer = nixpkgs.lib.nixosSystem {
      specialArgs = { inherit inputs; };
      modules = [ ./configuration.nix ];
    };
  };
}
```

```nix
# configuration.nix
{ inputs, pkgs, ... }:
{
  environment.systemPackages = [
    inputs.better-basic-tts.packages.${pkgs.stdenv.hostPlatform.system}.with-piper
  ];
  # Sound goes through ALSA; with PipeWire this has to be on:
  services.pipewire.alsa.enable = true;
}
```

With Home Manager, put the same package into `home.packages` in `home.nix` instead of
`environment.systemPackages`; one of the two is enough. (`home.nix` gets `inputs` from
`home-manager.extraSpecialArgs = { inherit inputs; };`.) The line about PipeWire belongs
in `configuration.nix` either way. `nix flake update better-basic-tts` followed by a
rebuild gets a newer version.

On a distribution other than NixOS, programs from Nix do not find the graphics driver
by themselves; use the installer below, or [nixGL](https://github.com/nix-community/nixGL).

### Any other Linux

From a checkout, with [Rust](https://rustup.rs) installed:

```bash
scripts/install-linux.sh
```

It says which system packages are missing (and the command to install them on Debian,
Ubuntu, Fedora, Arch and openSUSE), builds, and installs into `~/.local` with a menu
entry. `--uninstall` removes it again. CI also produces an archive with the finished
program and the same installer (`install.sh`); it needs glibc 2.39 or newer (Ubuntu
24.04, Debian 13, Fedora 40).

For a natural voice, see [Engines](#engines).

### macOS and Windows

See [Building](#building).

## Using it

Start `better-basic-tts`. A small panel appears.

| Button | Does | Key (panel focused) |
|--------|------|---------------------|
| 🐢 | slower (0.25× steps, applies immediately, mid-sentence) | `↓` or `-` |
| ⏪ | restart the sentence; press again to go to the previous one | `←` |
| ⏯ | pause / resume. With nothing loaded: read the clipboard | `Space` |
| ⏹ | stop | `Esc` |
| ⏩ | next sentence | `→` |
| 🐇 | faster | `↑` or `=` |

The line below the buttons is the whole text; the dot is where you are. Click or drag to
go somewhere else: while you drag, the sentence at that point is shown, and reading
continues there, from the start of that sentence, when you let go. That also works
while paused or stopped. Nothing has to be prepared for it: text is turned into speech
a few sentences ahead of where you are, not all at once.

Paste (`Ctrl+V` / `⌘V`) into the panel to read the clipboard. Rich text copied from
a browser, a word processor or an office suite keeps its headings, lists, quotes,
code blocks and tables (see [Rich text](#rich-text)).

The gear opens the settings. The first page is all most people need:

![Settings: voice, speed, pauses and the shortcut](docs/screenshots/settings-essentials.png)

The other pages go into detail: what is read (code, links, tables), voices by role,
the remaining shortcuts, and general behaviour.

![Settings: per-role voices](docs/screenshots/settings-roles.png)

### Global shortcuts

| Default | Action |
|---------|--------|
| `Ctrl+Alt+S` (`⌃⌥S` on macOS) | read the selected text; press again to stop |
| `Ctrl+Alt+P` | pause / resume |
| not set | one key for everything: read the selected text, press again to pause, again to continue |

Every transport action can have a global shortcut; set them under
**Settings → Shortcuts** (written like `Ctrl+Alt+S`, `Cmd+Shift+S`, `Alt+F9`).

How the selection is obtained:

| Platform | Mechanism |
|----------|-----------|
| Linux (X11, Wayland) | the *primary selection* — selected text is already available, nothing is simulated |
| macOS | the Accessibility API (`AXSelectedText`); if the app does not expose it, a simulated `⌘C` whose clipboard change is undone |
| Windows | a simulated `Ctrl+C` whose clipboard change is undone |

macOS asks for the **Accessibility** permission the first time (System Settings →
Privacy & Security → Accessibility).

**On Wayland** the desktop assigns the keys, not the application.

In **KDE Plasma**, open System Settings → Shortcuts → Add New → Application, and choose
Better Basic TTS. Everything it can do is listed there, and each can have a key:

| Entry | Runs | |
|-------|------|-|
| Read the selected text / stop | `speak-selection` | the same key starts and stops |
| Read the selected text / pause / resume | `toggle` | the same key starts, pauses and continues where it was |
| Pause / resume, Stop, Previous sentence, Next sentence, Slower, Faster, Read the clipboard | `pause`, `stop`, … | |

`toggle` finishes the text it has started. To read something else instead, stop first.

In other desktops, bind the commands to keys. They talk to the running panel (and
`speak-selection`, `toggle` and `speak-clipboard` start it if needed):

```bash
better-basic-tts speak-selection
```

```bash
better-basic-tts toggle
```

For example:

```
# Hyprland
bind = CTRL ALT, S, exec, better-basic-tts speak-selection
bind = CTRL ALT, P, exec, better-basic-tts pause
# Sway
bindsym Ctrl+Alt+s exec better-basic-tts speak-selection
bindsym Ctrl+Alt+p exec better-basic-tts pause
```

### Where the panel is

Under **Settings → General → Window**:

| Setting | |
|---------|-|
| Keep on top | above other windows (on by default) |
| Show on all desktops | the panel is there on whichever virtual desktop you switch to (on by default) |
| When nothing is being read | *Stay visible*, *Go behind other windows*, or *Hide* |

With the last two, the panel comes up when reading starts, without taking the keyboard
focus, and goes two seconds after it ends. It stays while reading is paused, while the
mouse is on it, and after you click on it until you click elsewhere. Starting the
program again, or `better-basic-tts show`, brings back a hidden panel.

| Platform | On top, behind, hidden | All desktops |
|----------|------------------------|--------------|
| KDE Plasma (Wayland) | yes, by asking KWin | yes, Activities included |
| Linux (X11) | yes | yes |
| macOS, Windows | yes, not yet used by a person | macOS only |
| Other Wayland desktops | no: use the compositor's window rules | no |

### Command line

```
better-basic-tts                     open the panel
better-basic-tts speak "text"        read text (also: --file FILE, or piped stdin)
better-basic-tts speak -o out.wav …  write a WAV file instead of playing
better-basic-tts speak --no-gui …    speak from the terminal and wait
better-basic-tts speak-selection     read the selected text; stop if reading
better-basic-tts toggle              read the selected text; pause; continue
better-basic-tts speak-clipboard
better-basic-tts pause | stop | previous | next | slower | faster | show
better-basic-tts engines             speech engines found on this computer
better-basic-tts voices              voices of the active engine
better-basic-tts explain "text"      show how text is split and what is spoken
                                     (any text source also takes --html, a .html
                                     file, or --clipboard)
better-basic-tts benchmark           how fast the engine is compared to playback
```

If reading ever pauses between sentences, `benchmark` shows whether the speech engine
is the reason (it compares how long each sentence takes to produce with how long it
takes to play, at your current speed and voice).

`explain` is handy for checking interpretation rules:

```
$ better-basic-tts explain 'Use Vec<String> when a < b. <script>alert(1)</script>'
  1 [paragraph] Use Vec<String> when a < b.
      spoken as: Use Vec of String when a less than b.
  2 [paragraph] <script>alert(1)</script>
      spoken as: script tag alert(1) closing script tag
```

## Engines

| id | Platform | Backend |
|----|----------|---------|
| `say` | macOS | the system voices, through `/usr/bin/say` (default for now) |
| `av` | macOS | the same voices through the native speech API, in-process — **experimental**, far lower latency |
| `winrt` | Windows 10+ | the system voices, `Windows.Media.SpeechSynthesis` |
| `espeak` | any; default on Linux | [eSpeak NG](https://github.com/espeak-ng/espeak-ng) if installed |
| *yours* | any | any local program that produces a WAV (see below) |

On macOS, starting `say` costs about a second per call, so sentences are sent to it
five at a time. The native engine (`engine = "av"`, or Settings → Essentials → Engine) has
no such cost — a sentence takes a few hundredths of a second once the voice is warm —
and is meant to become the default once it has been used on real Macs.

Linux has no bundled system voice, so install eSpeak NG as the baseline:

```bash
sudo apt install espeak-ng
```

eSpeak is clear but robotic. For natural-sounding voices on Linux (or anywhere), use
one of the neural adapters in [`contrib/engines`](contrib/engines/README.md):
**Piper** (about ten times faster than real time on one CPU core, some 200 MB of memory
while reading; included in the Nix package `with-piper`), **KittenTTS** (small, fast on a CPU, tested; included in `with-kitten`) or **NeuTTS** (voice cloning).

The engine is chosen under **Settings → Essentials → Engine**, once there is more than
one. `better-basic-tts engines` lists what was found.

With the Nix package `with-all` these are ready to choose from:

| Engine | Voices | Speed, compared to playback |
|--------|--------|-----------------------------|
| Piper | one, and any [you add](#adding-voices-to-piper), in many languages | 19× |
| KittenTTS | eight, English | 4× |
| KittenTTS nano | the same eight, from a smaller model | 10× |
| eSpeak NG | many languages, robotic | instant |

Measured on one computer, with two processor threads per engine; `better-basic-tts
benchmark` does it on yours. *Automatic* is Piper. KittenTTS's newer models (version 2)
are not included: they need several GB of further libraries.

### Adding voices to Piper

1. Listen to the [samples](https://rhasspy.github.io/piper-samples/) and download a
   voice: two files, `NAME.onnx` and `NAME.onnx.json`. Both are needed, with these
   names.
2. **Settings → Essentials → More voices → Open folder**, and put them there. The folder
   is `~/.local/share/piper-voices`.
3. Go back to the settings window and pick the voice.

Or from a terminal:

```bash
mkdir -p ~/.local/share/piper-voices && cd ~/.local/share/piper-voices && curl -L --remote-name-all https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_GB/alba/medium/en_GB-alba-medium.onnx{,.json}
```

On NixOS voices can also be part of the configuration, in a directory next to it (the
same goes for `with-all`):

```nix
(inputs.better-basic-tts.packages.${pkgs.stdenv.hostPlatform.system}.with-piper.override {
  voices = [ ./piper-voices ];
})
```

### Plugging in another local engine

Anything that can turn text into a WAV file can be an engine. Add it to the settings
file (`Settings → General → Open file`; `~/.config/better-basic-tts/settings.toml` on
Linux) and start the program again. The Nix packages set up their engines outside that
file, and yours is in addition to them; give it an `id` of its own (not `piper`,
`kitten` or `kitten-nano`).

```toml
[[engines]]
id = "piper"
name = "Piper"
program = "piper"
args = ["--model", "{voice}", "--length_scale", "{length_scale}", "--output_file", "{output}"]
voices = ["/home/me/voices/en_US-lessac-medium.onnx"]
```

The text is piped to the program's standard input (or written to a temp file if an
argument contains `{input}`); it is never placed on the command line and no shell is
involved. Placeholders: `{voice}`, `{rate}`, `{length_scale}` (= 1/rate), `{wpm}`,
`{pitch}`, `{output}`, `{input}`. Without `{output}` the WAV is read from standard
output; with `raw_sample_rate = 22050` standard output is taken as raw 16-bit mono
PCM instead.

Engines that are slow to start (neural models) should set `persistent = true` and
speak the small JSON line protocol described in
[`contrib/engines`](contrib/engines/README.md), so the model is loaded once. An engine
that finds its voices in a folder can name it with `voices_dir = "~/some/folder"`; the
settings window then offers to open it.

Packagers can offer engines without touching the user's settings: the environment
variable `BBTTS_ENGINES` names a TOML file with more `[[engines]]` entries.

## Customising how text is read

Everything lives in one TOML file, and most of it is editable in the settings window.

```toml
appearance = "system"      # system | light | dark
always_on_top = true
all_desktops = true        # be there on every virtual desktop
when_idle = "stay"         # stay | behind | hide: the panel while nothing is read
engine = "auto"            # or "say", "winrt", "espeak", or one of yours
voice = ""                 # empty = the engine's default voice
rate = 1.25
sentence_pause_ms = 90     # silence between sentences
paragraph_pause_ms = 320   # after paragraphs; headings and lists in proportion
interpreter = "auto"       # auto | plain | markdown | code | the id of a plugin
rich_text = true           # read the HTML of rich text copies (headings, lists, tables)
tables = "rows"            # rows | columns
angle_brackets = "smart"   # smart | literal | strip_tags | silent
urls = "domain"            # domain | full | skip

# One voice for headings, a longer pause after top-level ones.
[roles.heading]
voice = "Daniel"
rate = 0.9

[roles."heading.1"]
pause_after_ms = 700

# "List. Point. Milk. Point. Eggs. End of list."
[roles.list_item]
open = "List"
announce = "Point"
close = "End of list"

# Python code slower than other code; never read shell snippets.
[roles.code]
voice = "Fred"

[roles."code.python"]
rate = 0.85

[roles."code.sh"]
skip = true

# Comments in another voice.
[roles."code.comment"]
voice = "Samantha"

# Column headings stand out from the cells.
[roles."table.header"]
pitch = 1.15

# Pronunciation fixes, applied before anything else.
[[substitutions]]
pattern = "GPUI"
replacement = "G P U I"
case_sensitive = true

[[substitutions]]
pattern = 'v(\d+)\.(\d+)'
replacement = "version $1 point $2"
regex = true
roles = ["heading"]
```

### Roles

Every piece of text has a *role*. Roles are names; a dot makes a more specific kind,
and whatever is not set for the specific role is taken from the general one
(`code.python` → `code`). The Markdown interpreter produces `heading.1`–`heading.6`,
`paragraph`, `quote`, `list_item`, `code` / `code.<language>` with `code.comment`, and `table.header` with
`table.cell` (or `table.row`). Each role can set:

| Setting | Meaning |
|---------|---------|
| `voice`, `rate`, `pitch`, `volume` | how it sounds, relative to the main voice |
| `announce`, `announce_after` | words spoken before / after **each** block |
| `open`, `close` | words spoken once before / after a **run** of them (a whole list, a whole table) |
| `pause_after_ms` | silence after each block |
| `skip` | do not read it |

All of it is under **Settings → Voices by role**, where you can also add roles.

### Code

Code is read line by line. Comments are read as the prose they are, without their `#`,
`//`, `--`, `/* */` or `<!-- -->`, and get a role of their own, `code.comment`. What is
read is one choice under **Settings → What is read → Code**: code and comments, code
without comments, only the comments, or none of it.

Code is recognised in fenced Markdown blocks, in `<pre>` blocks of rich text, and in
plain text that is code as a whole, such as a selection from an editor. The language of
a fenced block decides what counts as a comment (`//` divides in Python); without one it
is guessed. If a selection is taken for something else, set **Read text as** to *Source
code*, or look at what is going on:

```
$ better-basic-tts explain 'x = 5  # number of retries'
  1 [code] x = 5
  2 [code.comment] number of retries
```

### Tables

Tables are read row by row, the way they are written. Set `tables = "columns"`
(Settings → What is read → Tables) to read them **column by column** instead: a column's
heading, then its cells from top to bottom, then the next column to the right. Each
cell is then its own sentence, so ⏪ / ⏩ step through cells.

### Rich text

When you copy from a web page, Google Docs, Word or similar, the application puts
two versions on the clipboard: plain text, and HTML. The plain text has lost the
structure — headings look like paragraphs, bullets are gone, table cells are
joined by tabs. So when HTML is there, it is converted to Markdown and read by the
Markdown interpreter: `<h2>` becomes `heading.2`, list items `list_item`,
`<pre class="language-python">` becomes `code.python`, tables become
`table.header` / `table.row`, and so on. Colours, fonts, emphasis and link
addresses are ignored; scripts, styles and hidden elements are never read; text
that merely looks like Markdown (`# 1`, `2 * 3`) stays text.

The plain text is read instead when:

- the HTML adds no structure — code editors such as VS Code copy a coloured
  rendering of the plain text, and if that text is Markdown source it is read as
  Markdown;
- **Settings → What is read → Use rich text formatting** is off, or **Read text as** is
  *Plain text*.

This works for the clipboard and, on Linux, the selection. On macOS a selection
read through the Accessibility API is plain text only; one read by a simulated
copy includes the HTML. Plugins receive the HTML in every case (see below).
Check what a copy turns into with:

```bash
better-basic-tts explain --clipboard
```

### Plugins

When settings are not enough, a plugin can rewrite how text is split into roles — a
few lines of Python (or anything else) that receive the blocks as JSON and return
them changed. They also receive the original HTML of rich text, to read anything
the built-in conversion leaves out. No recompiling; see [`contrib/interpreters`](contrib/interpreters/README.md)
for the protocol and a commented example.

```toml
interpreter = "example"

[[interpreters]]
id = "example"
program = "python3"
args = ["/path/to/contrib/interpreters/example_plugin.py"]
base = "markdown"
```

### How it works

```
plain text / HTML → sanitize → (HTML → Markdown) → interpreter → plugin → [block: role + text]
                  → sentences → speakable → engine → player
```

1. **Sanitize** — control characters, escape sequences and invisible / bidi
   characters are removed. If rich text was copied, its HTML is converted to
   Markdown when it has structure the plain text lost.
2. **Interpreter** — assigns a *role* to each block. Plain text and Markdown are built
   in; a plugin can post-process or replace them.
3. **Speakable** — URLs, your substitutions, then angle brackets. After this step the
   text sent to an engine contains no `<` or `>` at all, so no engine can mistake it
   for SSML or HTML.
4. **Role styles** — pick voice, rate, pitch, volume, announcements and pauses.
5. **Engine** — one sentence in, PCM out. Sentences are prepared ahead of the one being
   read, and each is handed to the audio stream before the previous one ends, so they
   follow each other without a seam. Engines with a high start-up cost per call (macOS
   `say` needs about a second however short the text) get several sentences per call;
   the audio is cut apart again at the silences inserted between them.
6. **Player** — owns the transport.

## Building

On Linux, `scripts/install-linux.sh` does all of this; with Nix, `nix develop` opens a
shell with everything needed. Otherwise, you need a recent stable Rust toolchain.

```bash
cargo build --release -p better-basic-tts
```

Linux build dependencies (Debian / Ubuntu names):

```bash
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb1-dev libasound2-dev libfontconfig-dev libfreetype-dev
```

macOS: wrap the binary in an app bundle so the Accessibility permission sticks:

```bash
scripts/bundle-macos.sh
```

Run the tests:

```bash
cargo test --workspace
```

### Layout

| Crate | What |
|-------|------|
| `crates/core` | text pipeline, engines, playback state machine, settings — no UI, fully unit-tested |
| `crates/platform` | global shortcuts, selection capture, single-instance IPC, placing the panel |
| `crates/app` | the GPUI panel, the settings window and the CLI |

## Known limitations

- **macOS / Windows are lightly tested.** They build and pass CI, but the simulated
  copy, the Accessibility lookup and the window behaviour need real-world use.
- The panel is the application: closing it quits, and global shortcuts only work
  while it is running (minimise it instead).
- **Wayland:** the desktop assigns the shortcuts ([how](#global-shortcuts)), and only
  on KDE Plasma can the panel place itself ([details](#where-the-panel-is)).
- The simulated copy on macOS / Windows restores *text* clipboard contents; a copied
  image or file would be replaced by the selection.
- Navigation is by sentence; there is no word highlighting. The position line measures
  text, not time, so it moves a little unevenly.
- No tray icon and no remembered window position yet.

## License

Boost Software License 1.0 — see [LICENSE](LICENSE). The turtle-and-rabbit transport
icons are original to this project.
