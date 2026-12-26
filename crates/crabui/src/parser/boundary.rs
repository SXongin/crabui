//! Shared statement-boundary scanner (`language.md` §1.4).

/// A raw statement candidate in prepared-source byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chunk {
    pub(super) start: usize,
    pub(super) end: usize,
}

/// Statement candidates plus whether the prepared input ended inside an
/// unclosed string or bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BoundaryScan {
    pub(super) chunks: Vec<Chunk>,
    pub(super) incomplete: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TernaryFrame {
    AwaitColon,
    AwaitElse { has_token: bool },
}

pub(super) fn scan(text: &str) -> BoundaryScan {
    let bytes = text.as_bytes();
    let mut chunks = Vec::new();
    let mut chunk_start = 0usize;
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut ternaries: Vec<TernaryFrame> = Vec::new();
    let mut index = 0usize;

    while index < bytes.len() {
        let byte = bytes[index];

        if let Some(active) = quote {
            if byte == b'\n' || escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active {
                quote = None;
            }
            index += 1;
            continue;
        }

        if byte == b'\n' {
            if depth == 0 {
                while matches!(
                    ternaries.last(),
                    Some(TernaryFrame::AwaitElse { has_token: true })
                ) {
                    ternaries.pop();
                }
                let ternary_open = !ternaries.is_empty();
                let next_is_question = next_line_starts_with_question(bytes, index + 1);
                if ternary_open || next_is_question {
                    index += 1;
                    continue;
                }
                chunks.push(Chunk {
                    start: chunk_start,
                    end: index,
                });
                chunk_start = index + 1;
                ternaries.clear();
            }
            index += 1;
            continue;
        }

        if depth == 0 && !byte.is_ascii_whitespace() && byte != b'?' && byte != b':' {
            if let Some(TernaryFrame::AwaitElse { has_token }) = ternaries.last_mut() {
                *has_token = true;
            }
        }

        if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            escaped = false;
            index += 1;
            continue;
        }

        if depth == 0 {
            if byte == b'?' {
                ternaries.push(TernaryFrame::AwaitColon);
                index += 1;
                continue;
            }
            if byte == b':' {
                while matches!(
                    ternaries.last(),
                    Some(TernaryFrame::AwaitElse { has_token: true })
                ) {
                    ternaries.pop();
                }
                if matches!(ternaries.last(), Some(TernaryFrame::AwaitColon)) {
                    if let Some(frame) = ternaries.last_mut() {
                        *frame = TernaryFrame::AwaitElse { has_token: false };
                    }
                }
                index += 1;
                continue;
            }
        }

        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        index += 1;
    }

    if chunk_start < bytes.len() {
        chunks.push(Chunk {
            start: chunk_start,
            end: bytes.len(),
        });
    }

    BoundaryScan {
        chunks,
        incomplete: quote.is_some() || depth > 0,
    }
}

fn next_line_starts_with_question(bytes: &[u8], mut index: usize) -> bool {
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\t' | b'\r' => index += 1,
            b'?' => return true,
            _ => return false,
        }
    }
    false
}
