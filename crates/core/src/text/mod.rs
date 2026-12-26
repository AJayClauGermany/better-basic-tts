//! Text pipeline: raw input → blocks with roles → speakable sentences.
//!
//! ```text
//! raw text ──sanitize──▶ interpreter ──▶ [Block{role,text}] ──plugin?──▶
//!          ──segment──▶ ──speakable──▶ ──announcements──▶ [Utterance]
//! ```
//!
//! Input is *always* treated as data. Nothing in the text can switch voices,
//! change the rate or inject markup into an engine: characters that engines
//! treat specially (angle brackets, `[[...]]` on macOS, ...) are either
//! spelled out or neutralised before synthesis. That also holds for text
//! that comes back from an interpreter plugin.

mod code;
pub mod html;
mod interpret;
pub mod plugin;
mod sanitize;
mod segment;
mod speakable;

pub use code::detect_code;
pub use interpret::{
    detect_markdown, interpret, Block, InterpreterKind, MarkdownOptions, TableOrder,
};
pub use plugin::{InterpreterPlugin, PluginInput};
pub use sanitize::sanitize;
pub use segment::split_sentences;
pub use speakable::{AngleBrackets, SpeakableOptions, Substitution, UrlMode};

use serde::{Deserialize, Serialize};

/// The structural role of a piece of text, such as `heading` or `quote`.
///
/// Roles are plain names, so interpreters and plugins can introduce new ones
/// without the rest of the app knowing about them. A dot makes a more
/// specific kind of a role: `code.python` is a `code`, `heading.2` is a
/// `heading`. Whatever is not configured for the specific role is taken from
/// the general one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Role(String);

impl From<String> for Role {
    fn from(name: String) -> Self {
        Role::new(&name)
    }
}

impl From<Role> for String {
    fn from(role: Role) -> Self {
        role.0
    }
}

impl Role {
    pub const PARAGRAPH: &'static str = "paragraph";
    pub const HEADING: &'static str = "heading";
    pub const QUOTE: &'static str = "quote";
    pub const CODE: &'static str = "code";
    /// A comment within code. Made from any `code` block, whatever its
    /// language, so there is no `code.python.comment`.
    pub const CODE_COMMENT: &'static str = "code.comment";
    pub const LIST_ITEM: &'static str = "list_item";
    pub const TABLE: &'static str = "table";

    /// The roles the built-in interpreters produce (possibly with a more
    /// specific suffix, e.g. `code.python`).
    pub const BUILT_IN: [&'static str; 7] = [
        Self::HEADING,
        Self::PARAGRAPH,
        Self::QUOTE,
        Self::CODE,
        Self::CODE_COMMENT,
        Self::LIST_ITEM,
        Self::TABLE,
    ];

    /// Make a role from a name. Names are lower case and may contain
    /// letters, digits, `_`, `-` and `.`; anything else is dropped. An empty
    /// name becomes `paragraph`.
    pub fn new(name: &str) -> Self {
        let cleaned: String = name
            .trim()
            .chars()
            .flat_map(char::to_lowercase)
            .map(|c| if c == ' ' { '_' } else { c })
            .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        let cleaned = cleaned.trim_matches('.');
        // No empty segments ("a..b").
        let cleaned = cleaned
            .split('.')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(".");
        if cleaned.is_empty() {
            Role(Self::PARAGRAPH.to_string())
        } else {
            Role(cleaned)
        }
    }

    pub fn paragraph() -> Self {
        Role(Self::PARAGRAPH.into())
    }
    pub fn heading() -> Self {
        Role(Self::HEADING.into())
    }
    pub fn quote() -> Self {
        Role(Self::QUOTE.into())
    }
    pub fn code() -> Self {
        Role(Self::CODE.into())
    }
    pub fn list_item() -> Self {
        Role(Self::LIST_ITEM.into())
    }

    /// A more specific kind of this role: `code` + `python` → `code.python`.
    pub fn specific(&self, kind: &str) -> Self {
        Role::new(&format!("{}.{}", self.0, kind))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The general role this one belongs to: `code.python` → `code`.
    pub fn root(&self) -> &str {
        self.0.split('.').next().unwrap_or(&self.0)
    }

    /// From general to specific: `code.python.3` → `code`, `code.python`,
    /// `code.python.3`.
    pub fn lineage(&self) -> impl Iterator<Item = &str> {
        let name = self.0.as_str();
        name.match_indices('.')
            .map(move |(i, _)| &name[..i])
            .chain(std::iter::once(name))
    }

    /// Is this role `base` or a more specific kind of it?
    pub fn is_a(&self, base: &str) -> bool {
        self.0 == base
            || (self.0.len() > base.len()
                && self.0.starts_with(base)
                && self.0.as_bytes()[base.len()] == b'.')
    }

    /// For display: `list_item` → "List item", `code.python` → "Code (python)".
    pub fn label(&self) -> String {
        let mut parts = self.0.splitn(2, '.');
        let root = parts.next().unwrap_or_default().replace('_', " ");
        let mut label = String::new();
        let mut chars = root.chars();
        if let Some(first) = chars.next() {
            label.extend(first.to_uppercase());
            label.push_str(chars.as_str());
        }
        if let Some(rest) = parts.next() {
            label.push_str(&format!(" ({})", rest.replace('_', " ")));
        }
        label
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One unit of speech: a sentence (or short fragment) with the role of the
/// block it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Utterance {
    pub role: Role,
    /// What is sent to the engine (symbols expanded, substitutions applied,
    /// announcements added).
    pub spoken: String,
    /// What the user sees in the UI (the original wording).
    pub display: String,
    /// True for the last sentence of its block; used to insert a longer pause.
    pub ends_block: bool,
}

/// Text to read, as it was copied: the plain-text flavour and, for rich
/// text, the HTML flavour next to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Input {
    pub text: String,
    pub html: Option<String>,
}

impl Input {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            html: None,
        }
    }

    /// Rich text. `text` may be empty (an HTML file has no plain flavour).
    pub fn rich(text: impl Into<String>, html: impl Into<String>) -> Self {
        let html: String = html.into();
        Self {
            text: text.into(),
            html: (!html.trim().is_empty()).then_some(html),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.html.as_deref().is_none_or(|h| h.trim().is_empty())
    }
}

impl From<&str> for Input {
    fn from(text: &str) -> Self {
        Input::plain(text)
    }
}

impl From<String> for Input {
    fn from(text: String) -> Self {
        Input::plain(text)
    }
}

impl From<&String> for Input {
    fn from(text: &String) -> Self {
        Input::plain(text.as_str())
    }
}

impl From<&Input> for Input {
    fn from(input: &Input) -> Self {
        input.clone()
    }
}

/// What is read, once the flavour of the input has been chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Sanitized text for the interpreter.
    pub text: String,
    /// True if `text` is Markdown made from the HTML flavour.
    pub from_html: bool,
    /// The sanitized HTML flavour, if there was one.
    pub html: Option<String>,
    /// The sanitized plain-text flavour.
    pub plain: String,
}

/// Choose between the plain and the HTML flavour of the input.
///
/// HTML is used when rich text is enabled, the interpreter is not "plain",
/// and the HTML has structure the plain text has lost (see
/// [`html::has_structure`]). Input with only HTML is always read from it: as
/// Markdown when it has structure, as its plain text otherwise.
pub fn resolve(input: &Input, opts: &TextOptions) -> Resolved {
    let mut plain = sanitize(&input.text);
    let html = input.html.as_deref().map(sanitize);
    let Some(h) = html.as_deref() else {
        return Resolved {
            text: plain.clone(),
            from_html: false,
            html,
            plain,
        };
    };
    let plain_is_markdown = detect_markdown(&plain);
    let only_html = plain.trim().is_empty();
    let use_html = (opts.rich_text
        && !matches!(
            opts.interpreter,
            InterpreterKind::Plain | InterpreterKind::Code
        ))
        || only_html;
    if use_html && html::has_structure(h, plain_is_markdown) {
        let md = html::to_markdown(h);
        if !md.trim().is_empty() {
            return Resolved {
                text: md,
                from_html: true,
                html,
                plain,
            };
        }
    }
    if only_html {
        // HTML without structure (a code editor's coloured copy): its text
        // is read like any plain text, Markdown detection included.
        plain = html::to_text(h);
    }
    Resolved {
        text: plain.clone(),
        from_html: false,
        html,
        plain,
    }
}

/// Options for the whole text pipeline.
#[derive(Debug, Clone)]
pub struct TextOptions {
    pub interpreter: InterpreterKind,
    /// Use the HTML flavour of rich text (headings, lists, tables) when
    /// there is one.
    pub rich_text: bool,
    pub markdown: MarkdownOptions,
    /// An external program that produces or rewrites the blocks.
    pub plugin: Option<InterpreterPlugin>,
    pub speakable: SpeakableOptions,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            interpreter: InterpreterKind::default(),
            rich_text: true,
            markdown: MarkdownOptions::default(),
            plugin: None,
            speakable: SpeakableOptions::default(),
        }
    }
}

/// Words to speak around a block, decided by the caller per role.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Announcement {
    /// Spoken before the block.
    pub before: String,
    /// Spoken after the block.
    pub after: String,
}

/// Where a block sits in a *run*: consecutive blocks of the same general
/// role, such as the items of one list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub starts_run: bool,
    pub ends_run: bool,
    /// False for what follows the first piece of a block of code that has
    /// been taken apart into code and comments.
    pub starts_block: bool,
    /// Likewise for the last piece.
    pub ends_block: bool,
}

/// Result of [`prepare_with`].
#[derive(Debug, Clone, Default)]
pub struct Prepared {
    pub utterances: Vec<Utterance>,
    /// Something went wrong that the user should know about, but reading can
    /// go ahead (for example, a plugin failed and was bypassed).
    pub warning: Option<String>,
    /// The text was read from its HTML flavour.
    pub from_html: bool,
}

/// Run the full pipeline without announcements.
pub fn prepare(raw: impl Into<Input>, opts: &TextOptions) -> Vec<Utterance> {
    prepare_with(raw, opts, |_| false, |_, _| Announcement::default()).utterances
}

/// Turn the input into blocks: choose a flavour, sanitize, interpret, then
/// let the plugin (if any) have its say. A failing plugin is bypassed and
/// reported. Also says whether the HTML flavour was read.
pub fn blocks(raw: impl Into<Input>, opts: &TextOptions) -> (Vec<Block>, Option<String>, bool) {
    let resolved = resolve(&raw.into(), opts);
    // Markdown made from HTML is read as Markdown whatever "auto" thinks.
    let kind = |k: InterpreterKind| {
        if resolved.from_html {
            InterpreterKind::Markdown
        } else {
            k
        }
    };
    let clean = &resolved.text;
    let Some(plugin) = &opts.plugin else {
        let blocks = interpret(clean, kind(opts.interpreter), &opts.markdown);
        return (blocks, None, resolved.from_html);
    };
    let base = match plugin.base {
        Some(k) => interpret(clean, kind(k), &opts.markdown),
        None => Vec::new(),
    };
    let input = PluginInput {
        text: clean,
        html: resolved.html.as_deref(),
        from_html: resolved.from_html,
        plain_text: Some(&resolved.plain),
    };
    match plugin::run(plugin, input, &base) {
        Ok(blocks) => (interpret::tidy(blocks), None, resolved.from_html),
        Err(err) => {
            let fallback = if plugin.base.is_some() {
                base
            } else {
                interpret(clean, kind(InterpreterKind::Auto), &opts.markdown)
            };
            (
                fallback,
                Some(format!(
                    "The \"{}\" plugin failed and was skipped: {err:#}",
                    plugin.name()
                )),
                resolved.from_html,
            )
        }
    }
}

/// Run the full pipeline.
///
/// * `skip` — roles that are not read at all.
/// * `announce` — words to speak around each block.
pub fn prepare_with(
    raw: impl Into<Input>,
    opts: &TextOptions,
    skip: impl Fn(&Role) -> bool,
    announce: impl Fn(&Role, Position) -> Announcement,
) -> Prepared {
    let (blocks, warning, from_html) = blocks(raw, opts);
    // Comments are taken out of code only now, so that plugins see (and may
    // return) whole blocks of code. The number says which block a piece is of.
    let pieces: Vec<(usize, Block)> = blocks
        .into_iter()
        .enumerate()
        .flat_map(|(n, block)| {
            code::split_comments(block)
                .into_iter()
                .map(move |piece| (n, piece))
        })
        .filter(|(_, piece)| !skip(&piece.role))
        .collect();
    let speakable = speakable::Speakable::new(&opts.speakable);

    let mut out: Vec<Utterance> = Vec::new();
    for (index, (number, block)) in pieces.iter().enumerate() {
        let previous = index.checked_sub(1).map(|i| &pieces[i]);
        let next = pieces.get(index + 1);
        let position = Position {
            starts_run: previous.is_none_or(|(_, b)| b.role.root() != block.role.root()),
            ends_run: next.is_none_or(|(_, b)| b.role.root() != block.role.root()),
            starts_block: previous.is_none_or(|(n, _)| n != number),
            ends_block: next.is_none_or(|(n, _)| n != number),
        };
        let first = out.len();
        let sentences = if block.role.is_a(Role::CODE_COMMENT) {
            segment::split_comment(&block.text)
        } else if block.role.is_a(Role::CODE) {
            segment::split_code(&block.text)
        } else {
            split_sentences(&block.text)
        };
        for sentence in sentences {
            let spoken = speakable.apply(&sentence, &block.role);
            // A sentence made only of punctuation has nothing to say.
            if !spoken.chars().any(|c| c.is_alphanumeric()) {
                continue;
            }
            out.push(Utterance {
                role: block.role.clone(),
                spoken,
                display: sentence,
                ends_block: false,
            });
        }
        if out.len() == first {
            continue;
        }
        // Announcements are made safe for engines like any other text.
        let announcement = announce(&block.role, position);
        let before = speakable.apply(&announcement.before, &block.role);
        let after = speakable.apply(&announcement.after, &block.role);
        if !before.is_empty() {
            out[first].spoken = join_spoken(&before, &out[first].spoken);
        }
        let last = out.last_mut().expect("the block produced sentences");
        if !after.is_empty() {
            last.spoken = join_spoken(&last.spoken, &after);
        }
        last.ends_block = position.ends_block;
    }
    Prepared {
        utterances: out,
        warning,
        from_html,
    }
}

/// Join two pieces of speech with a pause between them: a period is added
/// unless the first piece already ends in punctuation.
fn join_spoken(first: &str, second: &str) -> String {
    let first = first.trim_end();
    if first.ends_with(['.', ',', ':', ';', '!', '?', '…']) {
        format!("{first} {second}")
    } else {
        format!("{first}. {second}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_names() {
        assert_eq!(Role::new(" Code.Python ").as_str(), "code.python");
        assert_eq!(Role::new("List Item").as_str(), "list_item");
        assert_eq!(Role::new("a..b.").as_str(), "a.b");
        assert_eq!(Role::new("<script>").as_str(), "script");
        assert_eq!(Role::new("").as_str(), "paragraph");
        let role = Role::new("code.python.3");
        assert_eq!(
            role.lineage().collect::<Vec<_>>(),
            vec!["code", "code.python", "code.python.3"]
        );
        assert_eq!(role.root(), "code");
        assert!(role.is_a("code") && role.is_a("code.python") && role.is_a("code.python.3"));
        assert!(!role.is_a("cod") && !Role::new("codex").is_a("code"));
        assert_eq!(Role::new("list_item").label(), "List item");
        assert_eq!(Role::new("code.python").label(), "Code (python)");
        assert_eq!(Role::code().specific("Rust"), Role::new("code.rust"));
    }

    #[test]
    fn pipeline_keeps_angle_bracket_content() {
        let u = prepare("Use Vec<String> when a < b.", &TextOptions::default());
        assert_eq!(u.len(), 1);
        assert!(u[0].spoken.contains("less than"), "{}", u[0].spoken);
        assert!(u[0].spoken.contains("String"));
        assert!(!u[0].spoken.contains('<'));
        assert_eq!(u[0].display, "Use Vec<String> when a < b.");
    }

    #[test]
    fn markdown_roles_flow_through() {
        let opts = TextOptions {
            interpreter: InterpreterKind::Markdown,
            ..Default::default()
        };
        let u = prepare("# Title\n\nHello there. Second one.\n\n> A quote.\n", &opts);
        let roles: Vec<_> = u.iter().map(|u| u.role.as_str()).collect();
        assert_eq!(roles, vec!["heading.1", "paragraph", "paragraph", "quote"]);
        assert!(u[0].ends_block);
        assert!(!u[1].ends_block);
        assert!(u[2].ends_block);
    }

    #[test]
    fn rich_text_uses_the_html_structure() {
        // What a browser puts on the clipboard for a rendered page: the plain
        // flavour has lost the heading, the list and the table.
        let input = Input::rich(
            "Shopping\nMilk\nEggs\nItem\tPrice\nTea\t3",
            "<h2>Shopping</h2><ul><li>Milk</li><li>Eggs</li></ul>\
             <table><tr><th>Item</th><th>Price</th></tr><tr><td>Tea</td><td>3</td></tr></table>",
        );
        let prepared = prepare_with(
            &input,
            &TextOptions::default(),
            |_| false,
            |_, _| Announcement::default(),
        );
        assert!(prepared.from_html);
        let got: Vec<_> = prepared
            .utterances
            .iter()
            .map(|u| (u.role.as_str(), u.display.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("heading.2", "Shopping"),
                ("list_item", "Milk"),
                ("list_item", "Eggs"),
                ("table.header", "Item, Price."),
                ("table.row", "Tea, 3."),
            ]
        );

        // Turned off, or with the plain interpreter, the plain text is read.
        for opts in [
            TextOptions {
                rich_text: false,
                ..Default::default()
            },
            TextOptions {
                interpreter: InterpreterKind::Plain,
                ..Default::default()
            },
        ] {
            let prepared = prepare_with(&input, &opts, |_| false, |_, _| Announcement::default());
            assert!(!prepared.from_html);
            assert!(prepared
                .utterances
                .iter()
                .all(|u| u.role.as_str() == "paragraph"));
        }
    }

    #[test]
    fn highlighted_markdown_source_is_read_as_markdown() {
        // A code editor copies Markdown source with a coloured HTML rendering.
        let input = Input::rich(
            "# Title\n\n- one\n- two",
            "<div style='color:#ccc'><div><span style='color:#569cd6'># Title</span></div>\
             <br><div><span>- one</span></div><div><span>- two</span></div></div>",
        );
        let resolved = resolve(&input, &TextOptions::default());
        assert!(!resolved.from_html);
        let roles: Vec<_> = prepare(&input, &TextOptions::default())
            .into_iter()
            .map(|u| u.role.to_string())
            .collect();
        assert_eq!(roles, vec!["heading.1", "list_item", "list_item"]);
    }

    #[test]
    fn html_alone_is_read() {
        let input = Input::rich("", "<p>Only <b>HTML</b> here.</p><script>x()</script>");
        let u = prepare(&input, &TextOptions::default());
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].spoken, "Only HTML here.");
    }

    #[test]
    fn punctuation_only_is_dropped() {
        let u = prepare("Hello.\n\n---\n\n***\n\nBye.", &TextOptions::default());
        assert_eq!(u.len(), 2);
    }

    #[test]
    fn announcements_wrap_blocks_and_runs() {
        let opts = TextOptions {
            interpreter: InterpreterKind::Markdown,
            ..Default::default()
        };
        let text = "Intro.\n\n- One\n- Two. Still two.\n- Three\n\nOutro.";
        let prepared = prepare_with(
            text,
            &opts,
            |_| false,
            |role, position| {
                if !role.is_a("list_item") {
                    return Announcement::default();
                }
                Announcement {
                    before: if position.starts_run {
                        "List. Point".into()
                    } else {
                        "Point".into()
                    },
                    after: if position.ends_run {
                        "End of <list>".into()
                    } else {
                        String::new()
                    },
                }
            },
        );
        let spoken: Vec<_> = prepared
            .utterances
            .iter()
            .map(|u| u.spoken.as_str())
            .collect();
        assert_eq!(
            spoken,
            vec![
                "Intro.",
                "List. Point. One",
                "Point. Two.",
                "Still two.",
                // Announcements go through the same safety pass as the text.
                "Point. Three. End of list tag",
                "Outro.",
            ]
        );
        // What is shown stays what was written.
        assert_eq!(prepared.utterances[1].display, "One");
    }

    #[test]
    fn skipped_roles_do_not_break_runs() {
        let opts = TextOptions {
            interpreter: InterpreterKind::Markdown,
            ..Default::default()
        };
        let text = "- One\n\n```\ncode\n```\n\n- Two\n";
        let prepared = prepare_with(
            text,
            &opts,
            |role| role.is_a("code"),
            |_, position| Announcement {
                before: if position.starts_run {
                    "Open".into()
                } else {
                    String::new()
                },
                after: String::new(),
            },
        );
        let spoken: Vec<_> = prepared
            .utterances
            .iter()
            .map(|u| u.spoken.as_str())
            .collect();
        // With the code block skipped the two items are one list.
        assert_eq!(spoken, vec!["Open. One", "Two"]);
    }
}
