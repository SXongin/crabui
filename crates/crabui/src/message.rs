//! Tolerant OpenUI 1.0 message protocol (`prompt.md` §7).
//!
//! A stored message is plain text wrapped in `]]>openui:` marker lines:
//! `content` sections carry the program, an optional `context` section carries
//! host-defined text, and an optional `end` line marks a finished stream.
//! Parsing is tolerant and never returns an error or panics on arbitrary UTF-8.

const MARKER_PREFIX: &str = "]]>openui:";
const CONTENT_KIND: &str = "content";
const CONTEXT_KIND: &str = "context";
const END_KIND: &str = "end";

/// The tolerant view of one stored OpenUI message.
///
/// `content` is the body of the winning (last) `content` section, or the text
/// before the first marker when the message has no `content` marker.
/// `context` is the raw body of the last `context` section after the winning
/// content, when present. `attributes` holds the winning `content` marker's
/// decoded form-urlencoded pairs in source order, including unknown keys and
/// duplicate keys. `ended` reports whether an `end` marker followed the winning
/// content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// Body of the winning `content` section, or the preamble when no
    /// `content` marker exists.
    pub content: String,
    /// Raw body of the last `context` section after the winning content.
    pub context: Option<String>,
    /// Decoded attribute pairs of the winning `content` marker in source order.
    pub attributes: Vec<(String, String)>,
    /// Whether an `end` marker followed the winning `content` marker.
    pub ended: bool,
}

#[derive(Clone, Copy)]
struct SectionLine<'a> {
    text: &'a str,
    start: usize,
}

struct Section<'a> {
    kind: Option<&'a str>,
    query: &'a str,
    lines: Vec<SectionLine<'a>>,
}

impl<'a> Section<'a> {
    fn new() -> Self {
        Self {
            kind: None,
            query: "",
            lines: Vec::new(),
        }
    }
}

/// Internal parse result retaining the winning content's original byte map.
pub(crate) struct ParsedMessage {
    pub(crate) content: String,
    pub(crate) content_map: Vec<usize>,
    context: Option<String>,
    attributes: Vec<(String, String)>,
    ended: bool,
}

/// Parses one stored OpenUI message with the `prompt.md` §7 marker rules.
///
/// Markers count only at the start of a line, except a mid-line
/// `]]>openui:content` marker followed by `?`, a line end, or the end of the
/// message, which starts a new line there. Kinds are lowercase letters ending
/// at `?` or line end. The last `content` section wins; `context` and `end`
/// markers before it belong to an earlier attempt and are ignored; unknown
/// kinds are stripped with their bodies. `ended` is `true` only when an `end`
/// marker follows the winning `content` marker, so messages without a
/// `content` marker (including `]]>openui:end` alone) never set `ended`. Text
/// before the first marker is used as content only when no `content` marker
/// exists, and text after an `end` line stays with the section it interrupted.
///
/// Attribute queries decode as `application/x-www-form-urlencoded` (`+` is a
/// space, `%XX` is a byte, malformed escapes stay literal, and invalid UTF-8
/// bytes become `U+FFFD`). Missing or empty input yields an empty message with
/// `ended = false`.
pub fn parse_message(input: &str) -> Message {
    let parsed = parse_message_with_map(input);
    Message {
        content: parsed.content,
        context: parsed.context,
        attributes: parsed.attributes,
        ended: parsed.ended,
    }
}

pub(crate) fn parse_message_with_map(input: &str) -> ParsedMessage {
    let mut sections = vec![Section::new()];
    let mut end_section = None;
    let mut previous_line_was_marker = false;
    let mut segments = input.split('\n').peekable();
    let mut line_start = 0usize;

    while let Some(raw_line) = segments.next() {
        let has_newline = segments.peek().is_some();
        let start = line_start;
        let end = start + raw_line.len();
        line_start = end + usize::from(has_newline);
        let marker_view = if has_newline {
            raw_line.strip_suffix('\r').unwrap_or(raw_line)
        } else {
            raw_line
        };

        if !has_newline && raw_line.is_empty() && previous_line_was_marker {
            // The marker line's own line end split off this final empty
            // segment; it is not body text after the marker.
            previous_line_was_marker = false;
            continue;
        }

        if let Some((kind, query)) = marker_parts(marker_view) {
            push_marker(&mut sections, &mut end_section, kind, query);
            previous_line_was_marker = true;
            continue;
        }

        if let Some(position) = find_midline_content_marker(marker_view) {
            if let Some(current) = sections.last_mut() {
                current.lines.push(SectionLine {
                    text: &raw_line[..position],
                    start,
                });
            }
            if let Some((_, query)) = marker_parts(&marker_view[position..]) {
                push_marker(&mut sections, &mut end_section, CONTENT_KIND, query);
            }
            previous_line_was_marker = true;
            continue;
        }

        if let Some(current) = sections.last_mut() {
            current.lines.push(SectionLine {
                text: raw_line,
                start,
            });
        }
        previous_line_was_marker = false;
    }

    let winning_content_index = sections
        .iter()
        .rposition(|section| section.kind == Some(CONTENT_KIND));
    let winning_index = winning_content_index.unwrap_or(0);
    let Some(winning) = sections.get(winning_index) else {
        return ParsedMessage {
            content: String::new(),
            content_map: vec![input.len()],
            context: None,
            attributes: Vec::new(),
            ended: false,
        };
    };

    let (content, content_map) = build_content(&winning.lines, input.len());
    let attributes = if winning.kind == Some(CONTENT_KIND) {
        parse_attributes(winning.query)
    } else {
        Vec::new()
    };
    let context = sections
        .iter()
        .enumerate()
        .rev()
        .find(|(index, section)| *index > winning_index && section.kind == Some(CONTEXT_KIND))
        .map(|(_, section)| join_lines(&section.lines));
    let ended = match (winning_content_index, end_section) {
        (Some(content_index), Some(end_index)) => end_index >= content_index,
        _ => false,
    };

    ParsedMessage {
        content,
        content_map,
        context,
        attributes,
        ended,
    }
}

fn build_content(lines: &[SectionLine<'_>], empty_offset: usize) -> (String, Vec<usize>) {
    let Some(first) = lines.first() else {
        return (String::new(), vec![empty_offset]);
    };
    let mut text = String::new();
    let mut map = vec![first.start];
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
            map.push(line.start);
        }
        text.push_str(line.text);
        for offset in (line.start + 1)..=(line.start + line.text.len()) {
            map.push(offset);
        }
    }
    debug_assert_eq!(map.len(), text.len() + 1);
    (text, map)
}

fn join_lines(lines: &[SectionLine<'_>]) -> String {
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        text.push_str(line.text);
    }
    text
}

/// Writes one stored OpenUI message with its `prompt.md` §7 marker lines.
///
/// Attributes are written on the `content` marker line as
/// `application/x-www-form-urlencoded` pairs, preserving pair order: ASCII
/// alphanumerics and `*`, `-`, `.`, `_` stay literal, spaces become `+`, and
/// every other byte becomes uppercase `%XX` (so `@` becomes `%40`). The content
/// body follows the content marker, an optional `context` marker and raw body
/// follow when `context` is `Some`, and an `end` line follows when `ended` is
/// `true`. Every marker starts on its own line. For marker-safe content and
/// context (no marker line nor mid-line `content` marker and no trailing lone
/// carriage return before a marker boundary), [`parse_message`] recovers the
/// same `content`, `context`, `attributes`, and `ended` fields, including empty
/// content and trailing newlines.
pub fn build_message(message: &Message) -> String {
    let query = encode_attributes(&message.attributes);
    let mut out = String::new();
    out.push_str(MARKER_PREFIX);
    out.push_str(CONTENT_KIND);
    if !query.is_empty() {
        out.push('?');
        out.push_str(&query);
    }
    out.push('\n');
    out.push_str(&message.content);
    if let Some(context) = &message.context {
        out.push('\n');
        out.push_str(MARKER_PREFIX);
        out.push_str(CONTEXT_KIND);
        out.push('\n');
        out.push_str(context);
    }
    if message.ended {
        out.push('\n');
        out.push_str(MARKER_PREFIX);
        out.push_str(END_KIND);
    }
    out
}

fn encode_attributes(attributes: &[(String, String)]) -> String {
    let mut encoded = String::new();
    for (index, (key, value)) in attributes.iter().enumerate() {
        if index > 0 {
            encoded.push('&');
        }
        encode_component(key, &mut encoded);
        encoded.push('=');
        encode_component(value, &mut encoded);
    }
    encoded
}

fn encode_component(value: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'-' | b'.' | b'_') {
            out.push(char::from(byte));
        } else if byte == b' ' {
            out.push('+');
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
}

fn push_marker<'a>(
    sections: &mut Vec<Section<'a>>,
    end_section: &mut Option<usize>,
    kind: &'a str,
    query: &'a str,
) {
    close_current_section(sections);
    if kind == END_KIND {
        *end_section = Some(sections.len().saturating_sub(1));
    } else {
        sections.push(Section {
            kind: Some(kind),
            query,
            lines: Vec::new(),
        });
    }
}

fn close_current_section(sections: &mut [Section<'_>]) {
    let Some(section) = sections.last_mut() else {
        return;
    };
    let Some(last_line) = section.lines.last_mut() else {
        return;
    };
    if let Some(stripped) = last_line.text.strip_suffix('\r') {
        last_line.text = stripped;
    }
}

fn marker_parts(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix(MARKER_PREFIX)?;
    let kind_len = rest
        .as_bytes()
        .iter()
        .take_while(|byte| byte.is_ascii_lowercase())
        .count();
    if kind_len == 0 {
        return None;
    }
    let kind = &rest[..kind_len];
    let remainder = &rest[kind_len..];
    if remainder.is_empty() {
        Some((kind, ""))
    } else {
        remainder.strip_prefix('?').map(|query| (kind, query))
    }
}

fn find_midline_content_marker(line: &str) -> Option<usize> {
    let mut search_from = 0;
    while search_from < line.len() {
        let relative = line[search_from..].find(MARKER_PREFIX)?;
        let position = search_from + relative;
        if let Some((kind, _)) = marker_parts(&line[position..]) {
            if kind == CONTENT_KIND {
                return Some(position);
            }
        }
        search_from = position + 1;
    }
    None
}

fn parse_attributes(query: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        match pair.split_once('=') {
            Some((key, value)) => {
                attributes.push((decode_component(key), decode_component(value)));
            }
            None => attributes.push((decode_component(pair), String::new())),
        }
    }
    attributes
}

fn decode_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 < bytes.len() {
                    if let (Some(high), Some(low)) =
                        (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
                    {
                        decoded.push((high << 4) | low);
                        index += 3;
                        continue;
                    }
                }
                decoded.push(b'%');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Splits a streaming message source into the stable prefix and a trailing
/// partial marker line that must be held back (`prompt.md` §7.3).
///
/// The held-back tail is either a trailing incomplete line that is a prefix of
/// or starts with `]]>openui:`, or a trailing mid-line suffix that could still
/// become a `]]>openui:content` marker line. A newline releases the line, and
/// a line without a potential marker is returned unchanged. The later
/// streaming message parser (Spec 2) reuses this helper; Spec 1 adds no public
/// streaming API.
#[allow(dead_code)]
fn split_marker_holdback(source: &str) -> (&str, &str) {
    let line_start = match source.rfind('\n') {
        Some(index) => index + 1,
        None => 0,
    };
    let tail = &source[line_start..];
    if tail.is_empty() {
        return (source, "");
    }
    if MARKER_PREFIX.starts_with(tail) || tail.starts_with(MARKER_PREFIX) {
        return (&source[..line_start], tail);
    }

    let mut search_end = tail.len();
    while search_end > 0 {
        let Some(relative) = tail[..search_end].rfind("]]>") else {
            break;
        };
        let suffix = &tail[relative..];
        if is_potential_midline_content_marker(suffix) {
            let held_start = line_start + relative;
            return (&source[..held_start], &source[held_start..]);
        }
        if relative == 0 {
            break;
        }
        search_end = relative;
    }
    (source, "")
}

fn is_potential_midline_content_marker(suffix: &str) -> bool {
    if !suffix.starts_with("]]>") {
        return false;
    }
    let complete = "]]>openui:content";
    if complete.starts_with(suffix) {
        return true;
    }
    match suffix.strip_prefix(complete) {
        Some(remainder) => remainder.is_empty() || remainder.starts_with('?'),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::split_marker_holdback;

    fn assert_holdback(source: &str, expected_kept: &str, expected_held: &str) {
        let (kept, held) = split_marker_holdback(source);
        assert_eq!(
            (kept, held),
            (expected_kept, expected_held),
            "source: {source:?}"
        );
    }

    #[test]
    fn holds_back_partial_marker_prefixes() {
        assert_holdback("", "", "");
        assert_holdback("]]", "", "]]");
        assert_holdback("]]>open", "", "]]>open");
        assert_holdback("]]>openui:", "", "]]>openui:");
        assert_holdback("hello\n]]", "hello\n", "]]");
        assert_holdback("hello\n]]>open", "hello\n", "]]>open");
        assert_holdback("plain text", "plain text", "");
        assert_holdback("hello\n", "hello\n", "");
    }

    #[test]
    fn holds_back_incomplete_marker_and_unknown_lines() {
        assert_holdback("]]>openui:content", "", "]]>openui:content");
        assert_holdback("hello\n]]>openui:end", "hello\n", "]]>openui:end");
        assert_holdback(
            "hello\n]]>openui:content?v=2",
            "hello\n",
            "]]>openui:content?v=2",
        );
        assert_holdback("abc\n]]>openui:future?x=1", "abc\n", "]]>openui:future?x=1");
    }

    #[test]
    fn releases_markers_after_newline() {
        assert_holdback("]]>openui:end\n", "]]>openui:end\n", "");
        assert_holdback(
            "hello\n]]>openui:content?v=2\nroot = B()",
            "hello\n]]>openui:content?v=2\nroot = B()",
            "",
        );
        assert_holdback("abc\n]]>openui:future\n", "abc\n]]>openui:future\n", "");
    }

    #[test]
    fn holds_back_partial_mid_line_content_markers() {
        assert_holdback("root = A(\"Broken]]>", "root = A(\"Broken", "]]>");
        assert_holdback(
            "root = A(\"Broken]]>openui:con",
            "root = A(\"Broken",
            "]]>openui:con",
        );
        assert_holdback(
            "root = A(\"Broken]]>openui:content",
            "root = A(\"Broken",
            "]]>openui:content",
        );
        assert_holdback(
            "root = A(\"Broken]]>openui:content?v=2",
            "root = A(\"Broken",
            "]]>openui:content?v=2",
        );
        assert_holdback(
            "root = A(\"Broken]]>openui:content?v=2\nroot = B()",
            "root = A(\"Broken]]>openui:content?v=2\nroot = B()",
            "",
        );
    }

    #[test]
    fn ignores_non_marker_text_and_mid_line_non_content_markers() {
        assert_holdback("abc]]>openui:end", "abc]]>openui:end", "");
        assert_holdback("abc]]>openui:contentx", "abc]]>openui:contentx", "");
        assert_holdback("abc]]]x", "abc]]]x", "");
    }
}
