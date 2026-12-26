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
    let mut stack: Vec<u8> = Vec::new();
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
            if stack.is_empty() {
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

        if stack.is_empty() && !byte.is_ascii_whitespace() && byte != b'?' && byte != b':' {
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

        if stack.is_empty() {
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
            b'(' | b'[' | b'{' => stack.push(byte),
            b')' | b']' | b'}' => pop_matching(&mut stack, byte),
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
        incomplete: quote.is_some() || !stack.is_empty(),
    }
}

/// Suffix needed to implicitly close an incomplete pending tail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ImplicitClose {
    pub(super) suffix: String,
    pub(super) needed: bool,
}

/// Computes the implicit closing suffix for a pending tail (`language.md` §4.2).
///
/// An unterminated string is closed first, adding a backslash when the tail
/// ends mid-escape; unclosed brackets are then closed in reverse order.
/// Mismatched closing brackets are skipped and leave the bracket stack alone.
pub(super) fn implicit_close(text: &str) -> ImplicitClose {
    let bytes = text.as_bytes();
    let mut stack: Vec<u8> = Vec::new();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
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
        match byte {
            b'"' | b'\'' => {
                quote = Some(byte);
                escaped = false;
            }
            b'(' | b'[' | b'{' => stack.push(byte),
            b')' | b']' | b'}' => pop_matching(&mut stack, byte),
            _ => {}
        }
        index += 1;
    }

    let mut suffix = String::new();
    if let Some(active) = quote {
        if escaped {
            suffix.push('\\');
        }
        suffix.push(char::from(active));
    }
    for open in stack.iter().rev() {
        suffix.push(char::from(match open {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        }));
    }
    ImplicitClose {
        needed: quote.is_some() || !stack.is_empty(),
        suffix,
    }
}

fn pop_matching(stack: &mut Vec<u8>, close: u8) {
    let matches = match close {
        b')' => Some(b'('),
        b']' => Some(b'['),
        b'}' => Some(b'{'),
        _ => None,
    };
    if matches.is_some_and(|open| stack.last() == Some(&open)) {
        stack.pop();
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
