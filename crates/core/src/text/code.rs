//! Source code: telling code from comments, and code from prose.
//!
//! A comment is prose that happens to live in a program. It is read as prose
//! — without its `#`, `//` or `/* */` — under a role of its own,
//! [`Role::CODE_COMMENT`], so that it can have another voice or be skipped,
//! and so that the code around it can be skipped instead.
//!
//! This is a scanner, not a parser: it knows how comments and strings begin
//! and end in the common families of languages and nothing else.

use super::{Block, Role};
use regex::Regex;
use std::sync::LazyLock;

/// How comments are written in a family of languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Syntax {
    /// Markers that start a comment reaching to the end of the line.
    line: &'static [&'static str],
    /// Markers around a comment that may span lines.
    block: &'static [(&'static str, &'static str)],
    /// Triple-quoted strings on their own are documentation (Python).
    docstrings: bool,
}

const fn syntax(
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
) -> Syntax {
    Syntax {
        line,
        block,
        docstrings: false,
    }
}

const C_BLOCK: (&str, &str) = ("/*", "*/");
const MARKUP_BLOCK: (&str, &str) = ("<!--", "-->");

const NONE: Syntax = syntax(&[], &[]);
const HASH: Syntax = syntax(&["#"], &[]);
const PYTHON: Syntax = Syntax {
    docstrings: true,
    ..HASH
};
const HASH_AND_C_BLOCK: Syntax = syntax(&["#"], &[C_BLOCK]);
const HASH_AND_SLASH: Syntax = syntax(&["#", "//"], &[C_BLOCK]);
const POWERSHELL: Syntax = syntax(&["#"], &[("<#", "#>")]);
const SLASH: Syntax = syntax(&["//"], &[C_BLOCK]);
const C_BLOCK_ONLY: Syntax = syntax(&[], &[C_BLOCK]);
const SQL: Syntax = syntax(&["--"], &[C_BLOCK]);
const LUA: Syntax = syntax(&["--"], &[("--[[", "]]")]);
const HASKELL: Syntax = syntax(&["--"], &[("{-", "-}")]);
const SEMICOLON: Syntax = syntax(&[";"], &[]);
const INI: Syntax = syntax(&[";", "#"], &[]);
const PERCENT: Syntax = syntax(&["%"], &[]);
const MARKUP: Syntax = syntax(&[], &[MARKUP_BLOCK]);
const MARKUP_AND_SCRIPT: Syntax = syntax(&["//"], &[MARKUP_BLOCK, C_BLOCK]);

/// The comment syntax of a language as named after "```" or in a role
/// (`code.python`). `None` if we have not heard of it.
fn syntax_of(language: &str) -> Option<Syntax> {
    Some(match language {
        "python" | "py" | "python3" | "gdscript" | "starlark" | "bzl" => PYTHON,
        "sh" | "bash" | "zsh" | "fish" | "shell" | "console" | "shellsession" | "ruby" | "rb"
        | "perl" | "pl" | "yaml" | "yml" | "toml" | "make" | "makefile" | "cmake"
        | "dockerfile" | "docker" | "r" | "elixir" | "ex" | "exs" | "julia" | "jl" | "nim"
        | "crystal" | "tcl" | "awk" | "sed" | "nginx" | "graphql" | "gitignore" | "just"
        | "coffee" | "coffeescript" => HASH,
        "nix" => HASH_AND_C_BLOCK,
        "php" | "terraform" | "tf" | "hcl" => HASH_AND_SLASH,
        "powershell" | "ps1" | "pwsh" => POWERSHELL,
        "rust" | "rs" | "c" | "h" | "cpp" | "cpp11" | "cc" | "cxx" | "hpp" | "csharp" | "cs"
        | "java" | "javascript" | "js" | "mjs" | "jsx" | "typescript" | "ts" | "tsx" | "go"
        | "golang" | "swift" | "kotlin" | "kt" | "scala" | "dart" | "scss" | "sass" | "less"
        | "json" | "jsonc" | "json5" | "proto" | "protobuf" | "zig" | "solidity" | "glsl"
        | "wgsl" | "hlsl" | "verilog" | "groovy" | "gradle" | "d" | "objc" | "objective-c"
        | "objectivec" | "qml" | "cuda" => SLASH,
        "css" => C_BLOCK_ONLY,
        "sql" | "mysql" | "postgresql" | "postgres" | "sqlite" | "plsql" => SQL,
        "lua" | "luau" => LUA,
        "haskell" | "hs" | "elm" | "purescript" | "ada" | "vhdl" => HASKELL,
        "lisp" | "elisp" | "clojure" | "clj" | "cljs" | "scheme" | "racket" | "asm" | "nasm" => {
            SEMICOLON
        }
        "ini" | "conf" | "cfg" | "properties" | "systemd" => INI,
        "tex" | "latex" | "matlab" | "octave" | "erlang" | "erl" | "prolog" => PERCENT,
        "html" | "xml" | "svg" | "xhtml" => MARKUP,
        "vue" | "svelte" | "astro" => MARKUP_AND_SCRIPT,
        "text" | "txt" | "plain" | "plaintext" | "output" | "diff" | "patch" | "csv" | "log"
        | "markdown" | "md" => NONE,
        _ => return None,
    })
}

static HASH_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(#!|#+ |#+$|(def|class|elif|else|try|except|with|for|while|if)\b.*:\s*(#.*)?$|import \w|from \S+ import |@\w|(\$ |sudo |export |echo ))")
        .unwrap()
});
static SLASH_HINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^(//|/\*|\*/)|[;{}]\s*(//.*)?$)").unwrap());
static DASH_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(-- |--$|(?i:select|insert|update|delete|create|alter|from|where|join)\b|local |end$)",
    )
    .unwrap()
});

/// The comment syntax of code in an unknown language.
fn guess_syntax(text: &str) -> Syntax {
    let (mut hash, mut slash, mut dash, mut markup) = (0, 0, 0, 0);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        // The marker itself is better evidence than the shape of the code.
        let weight = |marker: &str| if line.starts_with(marker) { 3 } else { 1 };
        hash += HASH_HINT.is_match(line) as u32 * weight("#");
        slash += SLASH_HINT.is_match(line) as u32 * weight("/");
        dash += DASH_HINT.is_match(line) as u32 * weight("--");
        markup += (line.starts_with('<') && line.ends_with('>')) as u32;
    }
    let best = hash.max(slash).max(dash).max(markup);
    if best == 0 {
        // Nothing to go by: "#" and "//" are by far the most likely.
        HASH_AND_SLASH
    } else if best == slash {
        SLASH
    } else if best == hash {
        PYTHON
    } else if best == dash {
        SQL
    } else {
        MARKUP
    }
}

// ---------------------------------------------------------------------------
// Taking code apart
// ---------------------------------------------------------------------------

/// Take a block of code apart into code and comments, in reading order. Any
/// other block is returned as it is.
pub(crate) fn split_comments(block: Block) -> Vec<Block> {
    if !block.role.is_a(Role::CODE) || block.role.is_a(Role::CODE_COMMENT) {
        return vec![block];
    }
    let language = block.role.as_str()[Role::CODE.len()..].trim_start_matches('.');
    let syntax = if language.is_empty() {
        guess_syntax(&block.text)
    } else {
        syntax_of(language).unwrap_or_else(|| guess_syntax(&block.text))
    };
    let mut splitter = Splitter {
        role: block.role.clone(),
        code: String::new(),
        comment: String::new(),
        out: Vec::new(),
    };
    splitter.run(&block.text, &syntax);
    splitter.out
}

struct Splitter {
    role: Role,
    code: String,
    comment: String,
    out: Vec<Block>,
}

impl Splitter {
    fn run(&mut self, text: &str, syntax: &Syntax) {
        let mut rest = text;
        // Is there code before `rest` on the current line?
        let mut line_has_code = false;
        while let Some(c) = rest.chars().next() {
            let before = self.code.chars().next_back();
            if let Some((length, body)) = string_at(rest, before) {
                let own_line = !line_has_code
                    && rest[length..]
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .is_empty();
                if syntax.docstrings && own_line && is_triple(rest) {
                    self.add_comment(body, true);
                } else {
                    self.add_code(&rest[..length]);
                    line_has_code = true;
                }
                rest = &rest[length..];
                continue;
            }
            if let Some((open, close)) =
                syntax.block.iter().find(|(open, _)| rest.starts_with(open))
            {
                let inner = &rest[open.len()..];
                let (body, after) = inner.split_once(close).unwrap_or((inner, ""));
                self.add_comment(body, !line_has_code);
                rest = after;
                continue;
            }
            if let Some(marker) = syntax
                .line
                .iter()
                .find(|marker| starts_comment(rest, marker, before, line_has_code))
            {
                let end = rest.find('\n').unwrap_or(rest.len());
                // "////", "##" and "#!" are the same marker, emphasised.
                let emphasis = marker.chars().next().expect("markers are not empty");
                let body = rest[..end].trim_start_matches([emphasis, '!']);
                self.add_comment(body, !line_has_code);
                rest = &rest[end..];
                continue;
            }
            if c == '\n' {
                line_has_code = false;
            } else if !c.is_whitespace() {
                line_has_code = true;
            }
            self.add_code(&rest[..c.len_utf8()]);
            rest = &rest[c.len_utf8()..];
        }
        self.flush_code();
        self.flush_comment();
    }

    fn add_code(&mut self, text: &str) {
        // Line ends and indentation between two comment lines must not
        // separate them.
        if !text.trim().is_empty() {
            self.flush_comment();
        }
        self.code.push_str(text);
    }

    /// `own_line`: the comment does not follow code on the same line. Such
    /// comments belong together when they are on consecutive lines.
    fn add_comment(&mut self, body: &str, own_line: bool) {
        self.flush_code();
        for line in body.lines() {
            // The frame of `/** ... */` and of boxes drawn with stars.
            let line = line.trim().trim_start_matches('*').trim_end_matches('*');
            let line = line.trim();
            if line.chars().any(char::is_alphanumeric) {
                self.comment.push_str(line);
                self.comment.push('\n');
            } else {
                // An empty comment line or a ruler ends a paragraph.
                self.flush_comment();
            }
        }
        if !own_line {
            self.flush_comment();
        }
    }

    fn flush_code(&mut self) {
        let code = std::mem::take(&mut self.code);
        if !code.trim().is_empty() {
            self.out.push(Block::new(self.role.clone(), code.trim()));
        }
    }

    fn flush_comment(&mut self) {
        let comment = std::mem::take(&mut self.comment);
        if !comment.trim().is_empty() {
            self.out
                .push(Block::new(Role::new(Role::CODE_COMMENT), comment.trim()));
        }
    }
}

fn is_triple(text: &str) -> bool {
    text.starts_with("\"\"\"") || text.starts_with("'''")
}

/// If `text` starts with a string literal: its length, and what is between
/// the quotes. A quote that is never closed (an apostrophe, a Rust lifetime)
/// is not a string.
fn string_at(text: &str, before: Option<char>) -> Option<(usize, &str)> {
    for quote in ["\"\"\"", "'''"] {
        if let Some(inner) = text.strip_prefix(quote) {
            let end = inner.find(quote)?;
            return Some((end + 2 * quote.len(), &inner[..end]));
        }
    }
    let quote = text.chars().next().filter(|c| "\"'`".contains(*c))?;
    if quote == '\'' && before.is_some_and(|c| c.is_alphanumeric() || c == '&' || c == '<') {
        return None;
    }
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            c if c == quote => return Some((i + 1, &text[1..i])),
            // Only template strings go on over line ends.
            '\n' if quote != '`' => return None,
            _ => {}
        }
    }
    None
}

/// Does a line comment with this marker start here?
fn starts_comment(text: &str, marker: &str, before: Option<char>, line_has_code: bool) -> bool {
    let Some(after) = text.strip_prefix(marker) else {
        return false;
    };
    if marker == "//" {
        // Not the middle of "https://".
        return before != Some(':');
    }
    // "$#", "a--b", "\%" and "x;" are not comments.
    let apart = !line_has_code || before.is_none_or(char::is_whitespace);
    let next = after.chars().next();
    apart
        && match marker {
            // "--flag" is an option.
            "--" => next.is_none_or(|c| c.is_whitespace() || c == '-' || c == '|'),
            // After code, "#" needs a space: "color: #fff".
            "#" => !line_has_code || next.is_none_or(|c| c.is_whitespace() || c == '#'),
            _ => true,
        }
}

// ---------------------------------------------------------------------------
// Recognising code
// ---------------------------------------------------------------------------

/// Unmistakable: statements that end the way only code does, assignments,
/// definitions, imports.
static STRONG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
          ( [;{}] | \)\s*: | => | \w\(.*\) ) \s* (//.*|\#\s.*)? $
        | ^ [}\])]+ [;,]? $
        | ^ [\w.\[\]"'$:<>&*,\ ]{1,60}? \s* ( [-+*/|&:]?= | => ) \s* \S
        | ^ (def|fn|func|function|interface|impl|trait|namespace|typedef) \s+ \S+ .* [({:;]
        | ^ (pub|const|let|var|static|public|private|protected|async) \s .* [({=;]
        | ^ (import|from) \s+ [\w."'{*@/]+ ( \s+ (import|from|as) \s .* | ;? ) $
        | ^ \# \s* (include|define|ifdef|ifndef|endif|pragma) \b
        | ^ (SELECT|INSERT|UPDATE|DELETE|CREATE|ALTER) \s .* [*,;(=]
        "#,
    )
    .unwrap()
});
/// A comment after code.
static TRAILING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\S\s+(#|//|/\*)\s").unwrap());
/// Common in code, but possible elsewhere.
static WEAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
          ^ (if|elif|else|for|while|with|try|except|finally|switch|case|class|match) \b .* :$
        | ^ (return|break|continue|pass|raise|throw|yield|end|fi|done|esac) \b [^.!?]* $
        | ^ -?\s? [a-z_][\w.-]* : ( \s .* )? $
        | ^ (\$\ |sudo\ |cd\ |npm\ |npx\ |yarn\ |pnpm\ |git\ |cargo\ |pip3?\ |apt(-get)?\ |docker\ |nix(-\w+)?\ |echo\ |export\ |mkdir\ |curl\ |chmod\ |systemctl\ |python3?\ )
        | [,(\[] $
        "#,
    )
    .unwrap()
});

/// A sentence, whatever symbols are in it.
fn is_prose(line: &str) -> bool {
    line.ends_with(['.', '!', '?']) && line.split_whitespace().count() >= 5
}

/// Cheap heuristic: is this text, as a whole, source code?
///
/// Deliberately conservative, like [`super::detect_markdown`]: most of the
/// lines have to look like code, and prose *about* code stays prose.
pub fn detect_code(text: &str) -> bool {
    let (mut strong, mut weak, mut other) = (0u32, 0u32, 0u32);
    // "//" and "/*" are comments wherever they start a line; "# " may just as
    // well be a Markdown heading.
    let (mut comments, mut hashes) = (0u32, 0u32);
    let mut consecutive_hashes = false;
    let mut previous_was_hash = false;
    let mut in_comment = false;
    for line in text.lines().take(400) {
        let line = line.trim();
        let was_hash = std::mem::take(&mut previous_was_hash);
        if in_comment || line.starts_with("/*") {
            comments += 1;
            in_comment = !line.contains("*/");
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if line.starts_with("```") || line.starts_with("~~~") {
            return false;
        }
        if line.starts_with("//") || line.starts_with("#!") {
            comments += 1;
        } else if line.starts_with("# ") || line == "#" {
            hashes += 1;
            consecutive_hashes |= was_hash;
            previous_was_hash = true;
        } else if is_prose(line) {
            other += 1;
        } else if STRONG.is_match(line) {
            strong += 1;
            comments += TRAILING.is_match(line) as u32;
        } else if WEAK.is_match(line) {
            weak += 1;
        } else {
            other += 1;
        }
    }
    let code = strong + weak;
    if code == 0 {
        // Nothing but comments. A single "# line" is a heading.
        return other == 0 && (comments > 0 || consecutive_hashes);
    }
    let mostly_code = code > other;
    let evidence = strong >= 2 || (strong >= 1 && comments + hashes >= 1) || comments >= 1;
    // A config file or a list of commands: nothing in it is unmistakable, but
    // everything in it fits.
    let all_plausible = other == 0 && hashes >= 1;
    mostly_code && (evidence || all_plausible)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(role: &str, text: &str) -> Vec<(String, String)> {
        split_comments(Block::new(Role::new(role), text))
            .into_iter()
            .map(|b| {
                let kind = if b.role.is_a(Role::CODE_COMMENT) {
                    "comment"
                } else {
                    "code"
                };
                (kind.to_string(), b.text)
            })
            .collect()
    }

    fn check(role: &str, text: &str, expected: &[(&str, &str)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(split(role, text), expected, "{role}: {text}");
    }

    #[test]
    fn hash_comments() {
        check(
            "code.python",
            "# Load the config\n# from disk\nx = 5  # retries\n    #no space\nprint(\"a # b\")",
            &[
                ("comment", "Load the config\nfrom disk"),
                ("code", "x = 5"),
                ("comment", "retries"),
                ("comment", "no space"),
                ("code", "print(\"a # b\")"),
            ],
        );
        // Floor division is not a comment.
        check("code.python", "a = b // c", &[("code", "a = b // c")]);
        check(
            "code.sh",
            "#!/bin/sh\necho $# ${#name}",
            &[("comment", "/bin/sh"), ("code", "echo $# ${#name}")],
        );
    }

    #[test]
    fn slash_comments() {
        check(
            "code.rust",
            "//! Module docs.\n/// Item docs.\nfn f<'a>(x: &'a str) {} // don't",
            &[
                ("comment", "Module docs.\nItem docs."),
                ("code", "fn f<'a>(x: &'a str) {}"),
                ("comment", "don't"),
            ],
        );
        check(
            "code.js",
            "/**\n * Cache it.\n *\n * @param id the user\n */\nget(\"https://a.b/c\", id); /* now */ go();",
            &[
                ("comment", "Cache it."),
                ("comment", "@param id the user"),
                ("code", "get(\"https://a.b/c\", id);"),
                ("comment", "now"),
                ("code", "go();"),
            ],
        );
        // An unquoted address is not a comment either, nor is "#include".
        check(
            "code.c",
            "#include <a.h>\nsee https://a.b",
            &[("code", "#include <a.h>\nsee https://a.b")],
        );
    }

    #[test]
    fn other_languages() {
        check(
            "code.sql",
            "-- All users\nSELECT a--b FROM t; -- done",
            &[
                ("comment", "All users"),
                ("code", "SELECT a--b FROM t;"),
                ("comment", "done"),
            ],
        );
        check(
            "code.html",
            "<!-- The menu -->\n<a href=\"#top\">Up</a>",
            &[("comment", "The menu"), ("code", "<a href=\"#top\">Up</a>")],
        );
        check(
            "code.css",
            "a { color: #fff; } /* white */",
            &[("code", "a { color: #fff; }"), ("comment", "white")],
        );
        check(
            "code.lua",
            "--[[ Long\ncomment ]]\nx = 1",
            &[("comment", "Long\ncomment"), ("code", "x = 1")],
        );
        check("code.text", "# as it is", &[("code", "# as it is")]);
    }

    #[test]
    fn docstrings_are_comments_but_strings_are_not() {
        check(
            "code.python",
            "def f():\n    \"\"\"Say hello.\"\"\"\n    x = \"\"\"a\nb # c\"\"\"",
            &[
                ("code", "def f():"),
                ("comment", "Say hello."),
                ("code", "x = \"\"\"a\nb # c\"\"\""),
            ],
        );
    }

    #[test]
    fn unknown_languages_are_guessed() {
        check(
            "code",
            "# Greet\ndef hi():\n    return a // b",
            &[
                ("comment", "Greet"),
                ("code", "def hi():\n    return a // b"),
            ],
        );
        check(
            "code",
            "// Greet\nhi(); // now",
            &[("comment", "Greet"), ("code", "hi();"), ("comment", "now")],
        );
        check("code", "x // one", &[("code", "x"), ("comment", "one")]);
    }

    #[test]
    fn prose_is_left_alone() {
        let block = Block::new(Role::paragraph(), "Use # or // here.");
        assert_eq!(split_comments(block.clone()), vec![block]);
    }

    #[test]
    fn unfinished_comments_and_odd_input_do_not_panic() {
        for text in ["/*", "//", "#", "\"", "'''", "/* ü", "é // é", "`\n#"] {
            for role in ["code", "code.js", "code.python", "code.lua"] {
                split(role, text);
            }
        }
        check(
            "code.js",
            "a(); /* never closed",
            &[("code", "a();"), ("comment", "never closed")],
        );
    }

    #[test]
    fn detects_code() {
        for text in [
            "import os\n\n# Load the config\ndef load(path):\n    return os.path.join(path)",
            "// Fetch the user\nconst user = await fetch(url); // may throw",
            "# Install it\nnpm install\ncd app",
            "# Where to listen\nhost: localhost\nport: 80",
            "#include <stdio.h>\nint main() {\n  return 0;\n}",
            "/* Only a\n * comment. */",
            "# First line of a comment\n# and the second",
            "fn main() {\n    println!(\"hi\");\n}",
            "SELECT name, age\nFROM users;",
            "x = 5  # retries",
        ] {
            assert!(detect_code(text), "is code: {text}");
        }
    }

    #[test]
    fn prose_and_markdown_are_not_code() {
        for text in [
            "",
            "Hello world.",
            "# Title\n\nSome text here.\n\n- one\n- two",
            "# Title",
            "# Title\nAuthor: Ada Lovelace",
            "# Setup\n\n```sh\nnpm install\n```",
            "Call `foo(bar)` first; then wait.\nIt returns x = 5 in most cases.",
            "Dear all,\n\nplease read the following:\nthe meeting (see below) is at 5.",
            "Things to bring:\nmilk\neggs\nbread",
            "for example:\nthis is how it goes\nand how it ends",
            "I like C# // C++ is fine too.",
            "class of 2020\nwe remember",
        ] {
            assert!(!detect_code(text), "is not code: {text}");
        }
    }
}
