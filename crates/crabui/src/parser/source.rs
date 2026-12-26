//! OpenUI 1.0 source preparation (`language.md` §1.2).

use crate::diagnostics::Span;

/// Prepared source text plus a byte-boundary map back to the original source.
pub(super) struct PreparedSource {
    pub(super) text: String,
    pub(super) map: Vec<usize>,
}

impl PreparedSource {
    pub(super) fn span(&self, start: usize, end: usize) -> Span {
        Span::new(self.map[start], self.map[end])
    }
}

pub(super) fn prepare(source: &str) -> PreparedSource {
    let content = crate::message::parse_message(source).content;
    let (text, map) = if content == source {
        (source.to_owned(), (0..=source.len()).collect())
    } else {
        map_content(source, &content)
    };
    let (text, map) = extract_fences(&text, &map);
    let (text, map) = strip_comments(&text, &map);
    trim(&text, &map)
}

fn map_content(source: &str, content: &str) -> (String, Vec<usize>) {
    if content.is_empty() {
        let offset = source.len();
        return (String::new(), vec![offset]);
    }
    let base = source.rfind(content).unwrap_or(0);
    let map = (base..=base + content.len()).collect();
    (content.to_owned(), map)
}

struct Line {
    start: usize,
    end: usize,
    newline_end: usize,
}

fn lines_of(text: &str) -> Vec<Line> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' {
            let mut end = index;
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
            lines.push(Line {
                start,
                end,
                newline_end: index + 1,
            });
            start = index + 1;
        }
    }
    if start < bytes.len() {
        let mut end = bytes.len();
        if end > start && bytes[end - 1] == b'\r' {
            end -= 1;
        }
        lines.push(Line {
            start,
            end,
            newline_end: bytes.len(),
        });
    }
    lines
}

fn update_double_string(byte: u8, in_double: &mut bool, escaped: &mut bool) {
    if !*in_double {
        if byte == b'"' {
            *in_double = true;
            *escaped = false;
        }
    } else if *escaped {
        *escaped = false;
    } else if byte == b'\\' {
        *escaped = true;
    } else if byte == b'"' {
        *in_double = false;
    }
}

enum Piece {
    Slice(usize, usize),
    Break,
}

fn extract_fences(text: &str, map: &[usize]) -> (String, Vec<usize>) {
    let lines = lines_of(text);
    if !lines
        .iter()
        .any(|line| text[line.start..line.end].starts_with("```"))
    {
        return (text.to_owned(), map.to_vec());
    }

    let mut fences: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut current: Option<Vec<(usize, usize)>> = None;
    let mut in_double = false;
    let mut escaped = false;

    for line in &lines {
        let content = &text[line.start..line.end];
        if current.is_none() {
            if content.starts_with("```") {
                current = Some(Vec::new());
                in_double = false;
                escaped = false;
            }
            continue;
        }
        if !in_double && content.starts_with("```") {
            if let Some(contents) = current.take() {
                fences.push(contents);
            }
            in_double = false;
            escaped = false;
            continue;
        }
        if let Some(contents) = current.as_mut() {
            contents.push((line.start, line.end));
        }
        for &byte in content.as_bytes() {
            update_double_string(byte, &mut in_double, &mut escaped);
        }
        for &byte in text.as_bytes()[line.end..line.newline_end].iter() {
            update_double_string(byte, &mut in_double, &mut escaped);
        }
    }
    if let Some(contents) = current {
        fences.push(contents);
    }

    let mut pieces: Vec<Piece> = Vec::new();
    for (fence_index, contents) in fences.into_iter().enumerate() {
        if fence_index > 0 {
            pieces.push(Piece::Break);
        }
        for (line_index, (start, end)) in contents.into_iter().enumerate() {
            if line_index > 0 {
                pieces.push(Piece::Break);
            }
            pieces.push(Piece::Slice(start, end));
        }
    }

    let mut output = String::new();
    let mut output_map: Vec<usize> = Vec::new();
    for (piece_index, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Slice(start, end) => {
                if output_map.is_empty() {
                    output_map.push(map[*start]);
                }
                output.push_str(&text[*start..*end]);
                for &value in &map[*start + 1..=*end] {
                    output_map.push(value);
                }
            }
            Piece::Break => {
                let next_map = pieces[piece_index + 1..]
                    .iter()
                    .find_map(|next| match next {
                        Piece::Slice(start, _) => Some(map[*start]),
                        Piece::Break => None,
                    })
                    .or_else(|| output_map.last().copied())
                    .unwrap_or(map[0]);
                if output_map.is_empty() {
                    output_map.push(next_map);
                }
                output.push('\n');
                output_map.push(next_map);
            }
        }
    }
    if output_map.is_empty() {
        output_map.push(map[0]);
    }
    debug_assert_eq!(output_map.len(), output.len() + 1);
    (output, output_map)
}

fn strip_comments(text: &str, map: &[usize]) -> (String, Vec<usize>) {
    let bytes = text.as_bytes();
    let mut output: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut output_map: Vec<usize> = Vec::with_capacity(text.len() + 1);
    output_map.push(map[0]);

    let mut index = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(active) = quote {
            output.push(byte);
            output_map.push(map[index + 1]);
            index += 1;
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            continue;
        }

        if byte == b'/' && index + 1 < bytes.len() && bytes[index + 1] == b'/' {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if byte == b'#' {
            index += 1;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            escaped = false;
            output.push(byte);
            output_map.push(map[index + 1]);
            index += 1;
        } else {
            output.push(byte);
            output_map.push(map[index + 1]);
            index += 1;
        }
    }

    let output = String::from_utf8(output).expect("prepared source remains valid UTF-8");
    debug_assert_eq!(output_map.len(), output.len() + 1);
    (output, output_map)
}

fn trim(text: &str, map: &[usize]) -> PreparedSource {
    let start = text.len() - text.trim_start().len();
    let trimmed = text.trim();
    let end = start + trimmed.len();
    PreparedSource {
        text: trimmed.to_owned(),
        map: map[start..=end].to_vec(),
    }
}
