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
    /// Whether an `end` marker followed the winning content.
    pub ended: bool,
}

struct Section<'a> {
    kind: Option<&'a str>,
    query: &'a str,
    lines: Vec<&'a str>,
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

/// Parses one stored OpenUI message with the `prompt.md` §7 marker rules.
///
/// Markers count only at the start of a line, except a mid-line
/// `]]>openui:content` marker followed by `?`, a line end, or the end of the
/// message, which starts a new line there. Kinds are lowercase letters ending
/// at `?` or line end. The last `content` section wins; `context` and `end`
/// markers before it belong to an earlier attempt and are ignored; unknown
/// kinds are stripped with their bodies. Text before the first marker is used
/// as content only when no `content` marker exists, and text after an `end`
/// line stays with the section it interrupted.
///
/// Attribute queries decode as `application/x-www-form-urlencoded` (`+` is a
/// space, `%XX` is a byte, malformed escapes stay literal, and invalid UTF-8
/// bytes become `U+FFFD`). Missing or empty input yields an empty message with
/// `ended = false`.
pub fn parse_message(input: &str) -> Message {
    let mut sections = vec![Section::new()];
    let mut end_section = None;
    let mut previous_line_was_marker = false;
    let mut segments = input.split('\n').peekable();

    while let Some(raw_line) = segments.next() {
        let has_newline = segments.peek().is_some();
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
                current.lines.push(&raw_line[..position]);
            }
            if let Some((_, query)) = marker_parts(&marker_view[position..]) {
                push_marker(&mut sections, &mut end_section, CONTENT_KIND, query);
            }
            previous_line_was_marker = true;
            continue;
        }

        if let Some(current) = sections.last_mut() {
            current.lines.push(raw_line);
        }
        previous_line_was_marker = false;
    }

    let winning_index = sections
        .iter()
        .rposition(|section| section.kind == Some(CONTENT_KIND))
        .unwrap_or(0);
    let Some(winning) = sections.get(winning_index) else {
        return Message::default();
    };

    let content = winning.lines.join("\n");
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
        .map(|(_, section)| section.lines.join("\n"));
    let ended = match end_section {
        Some(index) => index >= winning_index,
        None => false,
    };

    Message {
        content,
        context,
        attributes,
        ended,
    }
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
    if let Some(stripped) = last_line.strip_suffix('\r') {
        *last_line = stripped;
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
