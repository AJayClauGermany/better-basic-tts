//! Rich text: HTML (what browsers, word processors and office suites put on
//! the clipboard next to the plain text) converted to Markdown.
//!
//! The plain-text flavour of a copy loses the structure: headings look like
//! paragraphs, list bullets disappear, table cells are joined by tabs. The
//! HTML flavour still has it, so when it is available it is turned into
//! Markdown and read by the Markdown interpreter. That keeps one place that
//! decides roles (`heading.1`, `list_item`, `code.python`, `table.cell`, …),
//! and plugins see Markdown whichever way the text arrived.
//!
//! Only structure is kept. Colours, fonts, emphasis and link targets are
//! dropped; scripts, styles, hidden elements and form controls are never
//! read. Text is escaped, so a `#` or `*` that was *text* in the HTML stays
//! text in the Markdown.

use scraper::{ElementRef, Html, Node};

/// Elements whose content is never read.
const SKIPPED: &[&str] = &[
    "script", "style", "head", "title", "meta", "link", "noscript", "template", "svg", "math",
    "button", "input", "select", "textarea", "option", "iframe", "object", "embed", "canvas",
    "audio", "video", "map", "dialog", "rp",
];

/// Elements that start a new block (the rest are inline).
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "ul",
    "ol",
    "li",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    "caption",
    "hr",
    "dl",
    "dt",
    "dd",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "figure",
    "figcaption",
    "details",
    "summary",
    "address",
    "fieldset",
    "legend",
    "form",
    "center",
    "body",
    "html",
    "listing",
    "xmp",
    "plaintext",
    "menu",
    "dir",
    "hgroup",
    "search",
];

/// Elements that carry structure the plain-text flavour of a copy loses.
const STRUCTURE: &[&str] = &[
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "ul",
    "ol",
    "li",
    "table",
    "blockquote",
    "dl",
    "hr",
];

/// Convert an HTML document or fragment to Markdown.
pub fn to_markdown(html: &str) -> String {
    let doc = Html::parse_document(strip_cf_html_header(html));
    let mut flow = Flow::default();
    flow.children(doc.root_element(), &Ctx::default());
    flow.finish().join("\n\n")
}

/// The text of an HTML document, one line per block, without any Markdown.
/// Used for HTML that carries no structure (a code editor's coloured copy),
/// so that its text goes through the usual plain / Markdown detection.
pub fn to_text(html: &str) -> String {
    let markdown = to_markdown(html);
    let mut out = String::with_capacity(markdown.len());
    let mut chars = markdown.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                // A hard break.
                Some('\n') => continue,
                Some(&next) if next.is_ascii_punctuation() => {
                    out.push(next);
                    chars.next();
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
    }
    out
}

/// Is the HTML worth reading instead of `plain`, the plain-text flavour of
/// the same copy?
///
/// Code editors put a coloured rendering of the plain text on the clipboard
/// (`<div><span style="color:…">…</span></div>`). That adds nothing — and if
/// the plain text is Markdown *source*, reading the rendering would read the
/// `#` and `*` aloud instead of treating them as Markdown. So HTML is used
/// only when it has real structure (headings, paragraphs, lists, tables,
/// quotes), or when it marks a code block and the plain text is not Markdown.
pub fn has_structure(html: &str, plain_is_markdown: bool) -> bool {
    let doc = Html::parse_document(strip_cf_html_header(html));
    let mut has_pre = false;
    for node in doc.root_element().descendants() {
        let Some(el) = ElementRef::wrap(node) else {
            continue;
        };
        let name = el.value().name();
        if is_hidden(el) || SKIPPED.contains(&name) {
            continue;
        }
        if STRUCTURE.contains(&name) || word_list_level(el).is_some() {
            return true;
        }
        has_pre |= name == "pre";
    }
    has_pre && !plain_is_markdown
}

/// Windows' clipboard format puts a header in front of the HTML
/// (`Version:0.9 StartHTML:… EndHTML:…`).
fn strip_cf_html_header(html: &str) -> &str {
    if html.trim_start().starts_with("Version:") {
        if let Some(start) = html.find('<') {
            return &html[start..];
        }
    }
    html
}

#[derive(Clone, Default)]
struct Ctx {
    /// Inside a table cell: `|` must be escaped, line breaks are spaces.
    in_cell: bool,
}

/// Collects the blocks of one container (the document, a quote, a list
/// item, a table cell).
#[derive(Default)]
struct Flow {
    /// Finished Markdown blocks.
    blocks: Vec<String>,
    /// The paragraph being collected.
    inline: String,
}

impl Flow {
    fn finish(mut self) -> Vec<String> {
        self.flush();
        self.blocks
    }

    fn flush(&mut self) {
        let text = std::mem::take(&mut self.inline);
        let text = escape_line_starts(text.trim_matches(|c: char| c == ' ' || c == '\n'));
        // A trailing hard break would swallow nothing; drop it.
        let text = text.trim_end_matches(['\\', '\n']).trim_end();
        if !text.is_empty() {
            self.blocks.push(text.to_string());
        }
    }

    fn push_block(&mut self, block: String) {
        self.flush();
        if !block.trim().is_empty() {
            self.blocks.push(block);
        }
    }

    fn push_text(&mut self, text: &str, ctx: &Ctx) {
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{00A0}' {
                if !self.inline.is_empty() && !self.inline.ends_with([' ', '\n']) {
                    self.inline.push(' ');
                }
                continue;
            }
            push_escaped(&mut self.inline, c, ctx);
        }
    }

    fn hard_break(&mut self, ctx: &Ctx) {
        if ctx.in_cell {
            self.push_text(" ", ctx);
            return;
        }
        let trimmed = self.inline.trim_end_matches(' ').len();
        self.inline.truncate(trimmed);
        if !self.inline.is_empty() {
            self.inline.push_str("\\\n");
        }
    }

    fn children(&mut self, el: ElementRef, ctx: &Ctx) {
        for child in el.children() {
            match child.value() {
                Node::Text(text) => self.push_text(text, ctx),
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child) {
                        self.element(child, ctx);
                    }
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, el: ElementRef, ctx: &Ctx) {
        let name = el.value().name();
        if SKIPPED.contains(&name) || is_hidden(el) || is_word_list_marker(el) {
            return;
        }
        if let Some(level) = heading_level(el) {
            let mut inner = Flow::default();
            inner.children(el, ctx);
            let text = inner.finish().join(" ").replace("\\\n", " ");
            self.push_block(format!("{} {}", "#".repeat(level), text));
            return;
        }
        if word_list_level(el).is_some() {
            let mut inner = Flow::default();
            inner.children(el, ctx);
            let marker = word_list_marker(el);
            self.push_block(list_item(&marker, &inner.finish().join("\n\n")));
            return;
        }
        match name {
            "br" => self.hard_break(ctx),
            "wbr" => {}
            "hr" => self.push_block("---".into()),
            "img" => {
                let alt = el.value().attr("alt").unwrap_or_default().trim();
                if !alt.is_empty() {
                    // The Markdown interpreter reads this as "Image: alt."
                    self.inline.push_str("![");
                    for c in alt.chars() {
                        push_escaped(&mut self.inline, c, ctx);
                    }
                    self.inline.push_str("]()");
                }
            }
            "code" | "kbd" | "samp" | "tt" | "var" if !has_block_descendant(el) => {
                let text = collapse(&el.text().collect::<String>());
                self.inline.push_str(&code_span(text.trim(), ctx));
            }
            "pre" | "listing" | "xmp" | "plaintext" => self.push_block(code_block(el)),
            "blockquote" => {
                let mut inner = Flow::default();
                inner.children(el, &Ctx::default());
                let body = inner.finish().join("\n\n");
                let quoted = body
                    .lines()
                    .map(|l| {
                        if l.is_empty() {
                            ">".into()
                        } else {
                            format!("> {l}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.push_block(quoted);
            }
            "ul" | "ol" | "menu" | "dir" => self.push_block(list(el)),
            // An item outside a list (fragments copied from the middle of one).
            "li" => {
                let mut inner = Flow::default();
                inner.children(el, &Ctx::default());
                self.push_block(list_item("-", &inner.finish().join("\n\n")));
            }
            "table" if ctx.in_cell || is_layout_table(el) => {
                self.flush();
                self.children(el, ctx);
                self.flush();
            }
            "table" => self.push_block(table(el)),
            _ if BLOCKS.contains(&name) => {
                self.flush();
                self.children(el, ctx);
                self.flush();
            }
            // Inline elements (spans, links, emphasis, Google Docs' wrapping
            // <b>): only their text matters. If they wrap blocks, the blocks
            // are handled where they are.
            _ => self.children(el, ctx),
        }
    }
}

fn push_escaped(out: &mut String, c: char, ctx: &Ctx) {
    match c {
        // Always special in Markdown (or as an entity / autolink start).
        '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '~' | '&' => {
            out.push('\\');
            out.push(c);
        }
        // Would split a table cell; harmless elsewhere.
        '|' => out.push_str("\\|"),
        '\n' if ctx.in_cell => out.push(' '),
        c => out.push(c),
    }
}

/// Characters that are only special at the start of a line: list markers,
/// setext underlines, ordered list numbers.
fn escape_line_starts(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        if line.starts_with(['-', '+', '=']) {
            out.push('\\');
            out.push_str(line);
        } else if digits > 0 && line[digits..].starts_with(['.', ')']) {
            out.push_str(&line[..digits]);
            out.push('\\');
            out.push_str(&line[digits..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn code_span(text: &str, ctx: &Ctx) -> String {
    if text.is_empty() {
        return String::new();
    }
    let text = if ctx.in_cell {
        text.replace('|', "\\|")
    } else {
        text.to_string()
    };
    let ticks = "`".repeat(longest_run(&text, '`') + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

fn longest_run(text: &str, c: char) -> usize {
    let (mut best, mut run) = (0, 0);
    for ch in text.chars() {
        run = if ch == c { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

fn heading_level(el: ElementRef) -> Option<usize> {
    let name = el.value().name();
    if let Some(level) = name
        .strip_prefix('h')
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=6).contains(n))
    {
        return Some(level);
    }
    // Word's title style is a paragraph, not a heading.
    let class = el.value().attr("class").unwrap_or_default();
    (name == "p" && class.split_whitespace().any(|c| c == "MsoTitle")).then_some(1)
}

fn is_hidden(el: ElementRef) -> bool {
    let v = el.value();
    if v.attr("hidden").is_some() || v.attr("aria-hidden") == Some("true") {
        return true;
    }
    let style: String = v
        .attr("style")
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    style.contains("display:none") || style.contains("mso-hide:all")
}

fn has_block_descendant(el: ElementRef) -> bool {
    el.descendants()
        .skip(1)
        .filter_map(ElementRef::wrap)
        .any(|e| BLOCKS.contains(&e.value().name()))
}

// ---------------------------------------------------------------------------
// Code blocks
// ---------------------------------------------------------------------------

fn code_block(el: ElementRef) -> String {
    let mut text = String::new();
    raw_text(el, &mut text);
    let text = text.trim_matches('\n').trim_end();
    if text.trim().is_empty() {
        return String::new();
    }
    let language = code_language(el).unwrap_or_default();
    let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
    format!("{fence}{language}\n{text}\n{fence}")
}

/// Text with whitespace preserved; `<br>` is a line break.
fn raw_text(el: ElementRef, out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) if e.name() == "br" => out.push('\n'),
            Node::Element(_) => {
                if let Some(child) = ElementRef::wrap(child) {
                    if !is_hidden(child) && !SKIPPED.contains(&child.value().name()) {
                        // Line-per-div renderings of code.
                        let block = matches!(child.value().name(), "div" | "p");
                        if block && !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        raw_text(child, out);
                        if block && !out.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// `language-python`, `lang-python`, `highlight-source-python` (GitHub) or
/// `data-lang`, on the element, a `<code>` inside it, or a parent.
fn code_language(el: ElementRef) -> Option<String> {
    let mut candidates: Vec<ElementRef> = vec![el];
    candidates.extend(el.children().filter_map(ElementRef::wrap));
    candidates.extend(el.ancestors().take(2).filter_map(ElementRef::wrap));
    for e in candidates {
        let v = e.value();
        if let Some(lang) = v.attr("data-lang").or(v.attr("data-language")) {
            return clean_language(lang);
        }
        for class in v.attr("class").unwrap_or_default().split_whitespace() {
            for prefix in ["language-", "lang-", "highlight-source-", "brush:"] {
                if let Some(lang) = class.strip_prefix(prefix) {
                    if let Some(lang) = clean_language(lang) {
                        return Some(lang);
                    }
                }
            }
        }
    }
    None
}

fn clean_language(lang: &str) -> Option<String> {
    let lang: String = lang
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '#'))
        .collect();
    (!lang.is_empty()).then_some(lang)
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

fn list(el: ElementRef) -> String {
    let ordered = el.value().name() == "ol";
    let mut number: u64 = el
        .value()
        .attr("start")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(1);
    let mut items: Vec<String> = Vec::new();
    for child in el.children() {
        let Some(child) = ElementRef::wrap(child) else {
            // Stray text directly in a list.
            if let Node::Text(t) = child.value() {
                let mut flow = Flow::default();
                flow.push_text(t, &Ctx::default());
                for block in flow.finish() {
                    items.push(list_item("-", &block));
                }
            }
            continue;
        };
        if is_hidden(child) || SKIPPED.contains(&child.value().name()) {
            continue;
        }
        let mut inner = Flow::default();
        match child.value().name() {
            "li" => inner.children(child, &Ctx::default()),
            // A list directly inside a list (invalid, but common): it belongs
            // to the item before it.
            "ul" | "ol" => {
                let nested = list(child);
                if let Some(last) = items.last_mut() {
                    let indent = last.chars().take_while(|c| *c != ' ').count() + 1;
                    last.push('\n');
                    last.push_str(&indent_lines(&nested, indent));
                    continue;
                }
                inner.push_block(nested);
            }
            _ => inner.element(child, &Ctx::default()),
        }
        let body = inner.finish().join("\n\n");
        if body.trim().is_empty() {
            continue;
        }
        let marker = if ordered {
            let m = format!("{number}.");
            number += 1;
            m
        } else {
            "-".to_string()
        };
        items.push(list_item(&marker, &body));
    }
    items.join("\n")
}

/// `marker` followed by `body`, continuation lines indented under it.
fn list_item(marker: &str, body: &str) -> String {
    let indent = marker.chars().count() + 1;
    let mut out = format!("{marker} ");
    out.push_str(indent_lines(body, indent).trim_start());
    out
}

fn indent_lines(text: &str, indent: usize) -> String {
    let pad = " ".repeat(indent);
    text.lines()
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{pad}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Word turns lists into paragraphs styled `mso-list:l0 level1 lfo1`.
fn word_list_level(el: ElementRef) -> Option<u32> {
    if el.value().name() != "p" {
        return None;
    }
    let style = el.value().attr("style")?.to_ascii_lowercase();
    let at = style.find("mso-list:")?;
    let rest = &style[at + "mso-list:".len()..];
    if rest.trim_start().starts_with("ignore") || rest.trim_start().starts_with("none") {
        return None;
    }
    let level = rest.find("level").map(|i| &rest[i + 5..]).and_then(|l| {
        l.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    });
    Some(level.unwrap_or(1))
}

/// The bullet or number Word writes before each list paragraph, in a span
/// styled `mso-list:Ignore`.
fn is_word_list_marker(el: ElementRef) -> bool {
    el.value().attr("style").is_some_and(|s| {
        s.to_ascii_lowercase()
            .replace(' ', "")
            .contains("mso-list:ignore")
    })
}

fn word_list_marker(el: ElementRef) -> String {
    let marker = el
        .descendants()
        .filter_map(ElementRef::wrap)
        .find(|e| is_word_list_marker(*e))
        .map(|e| collapse(&e.text().collect::<String>()))
        .unwrap_or_default();
    let digits: String = marker.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() && marker[digits.len()..].starts_with(['.', ')']) {
        format!("{digits}.")
    } else {
        "-".into()
    }
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// Tables used for page layout (e-mails, old web pages) hold blocks, not
/// data: their cells are read one after another.
fn is_layout_table(el: ElementRef) -> bool {
    if el.value().attr("role") == Some("presentation") {
        return true;
    }
    el.descendants()
        .skip(1)
        .filter_map(ElementRef::wrap)
        .any(|e| {
            matches!(
                e.value().name(),
                "table"
                    | "h1"
                    | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "ul"
                    | "ol"
                    | "blockquote"
                    | "pre"
            )
        })
}

fn table(el: ElementRef) -> String {
    let mut caption = String::new();
    let mut rows: Vec<(bool, Vec<String>)> = Vec::new();
    collect_rows(el, &mut rows, &mut caption, false);
    rows.retain(|(_, cells)| cells.iter().any(|c| !c.is_empty()));
    if rows.is_empty() {
        return caption;
    }
    let columns = rows.iter().map(|(_, c)| c.len()).max().unwrap_or(0).max(1);
    let line = |cells: &[String]| -> String {
        let mut out = String::from("|");
        for i in 0..columns {
            out.push(' ');
            out.push_str(cells.get(i).map(String::as_str).unwrap_or(""));
            out.push_str(" |");
        }
        out
    };
    let mut out = Vec::new();
    if !caption.is_empty() {
        out.push(caption);
        out.push(String::new());
    }
    // Markdown tables always have a header row; an empty one is not read.
    let (has_header, first) = (rows[0].0, &rows[0].1);
    if has_header {
        out.push(line(first));
    } else {
        out.push(line(&[]));
    }
    out.push(line(&vec!["---".to_string(); columns]));
    for (_, cells) in rows.iter().skip(usize::from(has_header)) {
        out.push(line(cells));
    }
    out.join("\n")
}

fn collect_rows(
    el: ElementRef,
    rows: &mut Vec<(bool, Vec<String>)>,
    caption: &mut String,
    in_head: bool,
) {
    for child in el.children().filter_map(ElementRef::wrap) {
        if is_hidden(child) {
            continue;
        }
        match child.value().name() {
            "caption" => {
                let mut flow = Flow::default();
                flow.children(child, &Ctx::default());
                *caption = flow.finish().join(" ");
            }
            "thead" => collect_rows(child, rows, caption, true),
            "tbody" | "tfoot" => collect_rows(child, rows, caption, false),
            "tr" => {
                let ctx = Ctx { in_cell: true };
                let mut cells = Vec::new();
                let mut all_th = true;
                for cell in child.children().filter_map(ElementRef::wrap) {
                    let name = cell.value().name();
                    if !matches!(name, "td" | "th") || is_hidden(cell) {
                        continue;
                    }
                    all_th &= name == "th";
                    let mut flow = Flow::default();
                    flow.children(cell, &ctx);
                    cells.push(flow.finish().join(" ").replace('\n', " "));
                    // A cell spanning several columns keeps the others in place.
                    let span: usize = cell
                        .value()
                        .attr("colspan")
                        .and_then(|s| s.trim().parse().ok())
                        .unwrap_or(1);
                    for _ in 1..span.min(64) {
                        cells.push(String::new());
                    }
                }
                let header = rows.is_empty() && (in_head || (all_th && !cells.is_empty()));
                rows.push((header, cells));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_becomes_markdown() {
        let md = to_markdown(
            "<h1>Title</h1><p>Some <b>bold</b> and <a href='http://x'>a link</a>.</p>\
             <ul><li>one</li><li>two<ul><li>nested</li></ul></li></ul>\
             <ol start=3><li>three</li><li>four</li></ol>\
             <blockquote><p>Quoted</p></blockquote>",
        );
        assert_eq!(
            md,
            "# Title\n\nSome bold and a link.\n\n- one\n- two\n\n  - nested\n\n3. three\n4. four\n\n> Quoted"
        );
    }

    #[test]
    fn text_that_looks_like_markdown_stays_text() {
        let md = to_markdown("<p># not a heading, 2 * 3 * 4, a_b_c, [x](y) &lt;b&gt; &amp;amp;</p><p>1. not a list</p><p>- nor this</p>");
        let blocks = crate::text::interpret(
            &md,
            crate::text::InterpreterKind::Markdown,
            &Default::default(),
        );
        let texts: Vec<_> = blocks
            .iter()
            .map(|b| (b.role.as_str(), b.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            vec![
                (
                    "paragraph",
                    "# not a heading, 2 * 3 * 4, a_b_c, [x](y) <b> &amp;"
                ),
                ("paragraph", "1. not a list"),
                ("paragraph", "- nor this"),
            ]
        );
    }

    #[test]
    fn scripts_styles_and_hidden_things_are_not_read() {
        let md = to_markdown(
            "<html><head><title>T</title><style>p{color:red}</style></head><body>\
             <script>alert(1)</script><p>Visible</p><p hidden>Hidden</p>\
             <span style='display: none'>gone</span><!-- comment --></body></html>",
        );
        assert_eq!(md, "Visible");
    }

    #[test]
    fn code_blocks_keep_whitespace_and_language() {
        let md = to_markdown(
            "<div class='highlight highlight-source-python'><pre><span>def f():</span>\n    <span>return 1</span></pre></div>\
             <pre><code class='language-rust'>let a = `b`;</code></pre><p>Use <code>a|b</code> now</p>",
        );
        assert_eq!(
            md,
            "```python\ndef f():\n    return 1\n```\n\n```rust\nlet a = `b`;\n```\n\nUse `a|b` now"
        );
    }

    #[test]
    fn tables() {
        let md = to_markdown(
            "<table><thead><tr><th>Name</th><th>Note</th></tr></thead>\
             <tbody><tr><td>Ada</td><td>a | b</td></tr><tr><td colspan=2>wide</td></tr></tbody></table>",
        );
        assert_eq!(
            md,
            "| Name | Note |\n| --- | --- |\n| Ada | a \\| b |\n| wide |  |"
        );
        // Without a header row the header is empty (and not read).
        let md = to_markdown("<table><tr><td>a</td><td>b</td></tr></table>");
        assert_eq!(md, "|  |  |\n| --- | --- |\n| a | b |");
    }

    #[test]
    fn layout_tables_are_read_as_blocks() {
        let md = to_markdown("<table><tr><td><h2>News</h2><p>Body</p></td></tr></table>");
        assert_eq!(md, "## News\n\nBody");
    }

    #[test]
    fn google_docs_wrapper() {
        let md = to_markdown(
            "<meta charset='utf-8'><b style='font-weight:normal;' id='docs-internal-guid-1'>\
             <h2 dir='ltr'><span style='color:#000'>Plan</span></h2>\
             <ul><li dir='ltr'><p dir='ltr' role='presentation'><span>First</span></p></li></ul>\
             <br><p dir='ltr'><span style='font-weight:700'>Done</span><span>.</span></p></b>",
        );
        assert_eq!(md, "## Plan\n\n- First\n\nDone.");
    }

    #[test]
    fn word_lists() {
        let md = to_markdown(
            "<p class=MsoTitle>Report</p>\
             <p class=MsoListParagraphCxSpFirst style='text-indent:-18pt;mso-list:l0 level1 lfo1'>\
             <![if !supportLists]><span style='font-family:Symbol'><span style='mso-list:Ignore'>·\
             <span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;</span></span></span><![endif]>\
             Milk<o:p></o:p></p>\
             <p class=MsoListParagraphCxSpLast style='mso-list:l1 level1 lfo2'>\
             <span style='mso-list:Ignore'>2.<span>&nbsp;</span></span>Eggs</p>",
        );
        assert_eq!(md, "# Report\n\n- Milk\n\n2. Eggs");
    }

    #[test]
    fn line_breaks() {
        assert_eq!(to_markdown("<p>one<br>- two<br></p>"), "one\\\n\\- two");
    }

    #[test]
    fn windows_header_is_skipped() {
        let html = "Version:0.9\r\nStartHTML:00000097\r\nEndHTML:00000170\r\n\
                    <html><body><!--StartFragment--><h3>Hi</h3><!--EndFragment--></body></html>";
        assert_eq!(to_markdown(html), "### Hi");
    }

    #[test]
    fn plain_text_of_unstructured_html() {
        let editor = "<div><div><span style='color:#569cd6'># Title</span></div><div><br></div>\
                      <div><span>- a_b</span><br>* c</div></div>";
        assert_eq!(to_text(editor), "# Title\n\n- a_b\n* c");
    }

    #[test]
    fn when_html_is_worth_it() {
        // A code editor's coloured copy of Markdown source.
        let editor = "<div style='color:#d4d4d4'><div><span style='color:#569cd6'># Title</span></div></div>";
        assert!(!has_structure(editor, true));
        assert!(!has_structure(editor, false));
        // A JetBrains-style copy: one <pre>.
        assert!(!has_structure("<pre>## x</pre>", true));
        assert!(has_structure("<pre>fn main() {}</pre>", false));
        // A rendered page.
        assert!(has_structure("<h1>Title</h1>", true));
        assert!(has_structure("<p>Text</p>", false));
    }
}
