//! Text and local scrollable blocks only. Never resolve external URLs or HTML.
use crate::desktop::{Block, model};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use slint::ModelRc;
pub fn block(kind: &str, text: &str) -> Block {
    Block {
        kind: kind.into(),
        text: text.into(),
        ..Block::default()
    }
}

pub fn render(input: &str) -> ModelRc<Block> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut kind = "text";
    let mut cells: Vec<slint::SharedString> = Vec::new();
    let mut cols = 0;
    let mut lists = Vec::new();
    let mut marker = String::new();
    let mut links = Vec::new();
    let mut strikes = Vec::new();
    let flush =
        |out: &mut Vec<Block>, kind: &str, text: &mut String, marker: &mut String, depth: usize| {
            if !text.trim().is_empty() {
                out.push(Block {
                    marker: std::mem::take(marker).into(),
                    depth: depth as i32,
                    ..block(kind, text.trim_end())
                })
            }
            text.clear();
        };
    for e in Parser::new_ext(
        input,
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH,
    ) {
        match e {
            // Text decoration is renderer-dependent. Keep the deletion visible
            // in every block without altering literal tildes or the raw message.
            Event::Start(Tag::Strikethrough) => strikes.push(text.len()),
            Event::End(TagEnd::Strikethrough) => {
                if let Some(start) = strikes.pop() {
                    let removed = text.split_off(start);
                    text.push_str(&together::tr!("[Crossed out · {}]", removed));
                }
            }
            Event::Start(Tag::Heading { .. }) => kind = "heading",
            Event::Start(Tag::CodeBlock(_)) => kind = "code",
            Event::Start(Tag::List(first)) => {
                flush(&mut out, kind, &mut text, &mut marker, lists.len());
                lists.push(first)
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                marker.clear();
                if let Some(Some(n)) = lists.last_mut() {
                    marker = format!("{}.", *n);
                    *n += 1
                } else {
                    marker.push('•')
                }
            }
            Event::TaskListMarker(v) => marker.push_str(if v { " ☑" } else { " ☐" }),
            Event::Text(s) | Event::Code(s) | Event::Html(s) | Event::InlineHtml(s) => {
                text.push_str(&s)
            }
            Event::Start(Tag::Link { dest_url, .. }) => links.push(dest_url),
            Event::End(TagEnd::Link) => {
                if let Some(url) = links.pop()
                    && !text.ends_with(url.as_ref())
                {
                    text.push_str(&format!(" ({url})"))
                }
            }
            Event::Start(Tag::Table(align)) => {
                cols = align.len() as i32;
            }
            Event::End(TagEnd::TableCell) => {
                cells.push(std::mem::take(&mut text).into());
            }
            Event::End(TagEnd::Table) => {
                out.push(Block {
                    marker: std::mem::take(&mut marker).into(),
                    depth: lists.len() as i32,
                    kind: "table".into(),
                    columns: cols,
                    rows: model(
                        cells
                            .chunks(cols.max(1) as usize)
                            .map(|row| model(row.to_vec()))
                            .collect(),
                    ),
                    ..Default::default()
                });
                cells.clear();
            }
            Event::SoftBreak | Event::HardBreak => text.push('\n'),
            Event::End(
                TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::CodeBlock | TagEnd::Item,
            ) => {
                flush(&mut out, kind, &mut text, &mut marker, lists.len());
                if matches!(e, Event::End(TagEnd::Item)) {
                    marker.clear();
                }
                kind = "text"
            }
            _ => {}
        }
    }
    flush(&mut out, kind, &mut text, &mut marker, lists.len());
    if out.is_empty() && !input.is_empty() {
        out.push(block("text", input))
    }
    model(out)
}

// Keep only enough plain text to measure three wrapped lines. The fourth
// line signals overflow even if the first three are short.
pub fn chat_preview(blocks: &ModelRc<Block>) -> String {
    use slint::Model;
    let mut preview = String::new();
    let mut lines = 0;
    let mut append = |line: &str| {
        if lines > 0 {
            preview.push('\n');
        }
        lines += 1;
        preview.extend(line.chars().take(1024));
        lines == 4
    };
    for block in blocks.iter() {
        if block.kind == "table" {
            for row in block.rows.iter() {
                if append(&row.iter().collect::<Vec<_>>().join(" · ")) {
                    return preview;
                }
            }
        } else {
            for (i, line) in block.text.lines().enumerate() {
                let done = if i == 0 && !block.marker.is_empty() {
                    append(&format!("{} {line}", block.marker))
                } else {
                    append(line)
                };
                if done {
                    return preview;
                }
            }
        }
    }
    preview
}

pub fn activity_detail(text: &str) -> ModelRc<Block> {
    if text
        .lines()
        .any(|l| l.starts_with("@@ ") || l.starts_with("+ ") || l.starts_with("- "))
    {
        let mut out = vec![];
        let mut last = "";
        let mut lines = vec![];
        for line in text.lines() {
            let kind = if line.starts_with('+') {
                "add"
            } else if line.starts_with('-') {
                "del"
            } else {
                "text"
            };
            if kind != last && !lines.is_empty() {
                out.push(block(last, &lines.join("\n")));
                lines.clear()
            }
            lines.push(line);
            last = kind;
        }
        out.push(block(last, &lines.join("\n")));
        model(out)
    } else {
        model(vec![block("text", text)])
    }
}

// Wrap once per width. The reader can now compute the height without asking
// the renderer to shape the full tool output on every scroll or highlight.
pub fn activity_lines(parts: ModelRc<Block>, columns: i32) -> ModelRc<Block> {
    use slint::Model;
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;

    let columns = columns.max(1) as usize;
    let mut lines = Vec::new();
    for part in parts.iter() {
        let text = part.text.replace("\r\n", "\n").replace('\t', "    ");
        for line in text.split([
            '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
        ]) {
            // Large single-line JSON and command arguments are often ASCII.
            if line.is_ascii() {
                let mut rest = line;
                while rest.len() > columns {
                    lines.push(block(&part.kind, &rest[..columns]));
                    rest = &rest[columns..];
                }
                lines.push(block(&part.kind, rest));
                continue;
            }
            let mut start = 0;
            let mut used = 0;
            for (i, glyph) in line.grapheme_indices(true) {
                let width = glyph.width().max(1);
                if used + width > columns && i > start {
                    lines.push(block(&part.kind, &line[start..i]));
                    start = i;
                    used = 0;
                }
                used += width;
            }
            lines.push(block(&part.kind, &line[start..]));
        }
    }
    model(lines)
}
