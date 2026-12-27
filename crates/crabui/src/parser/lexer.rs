//! Hand-written, non-failing lexer with UTF-8 byte spans.

use crate::diagnostics::Span;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum TokenKind {
    Identifier(String),
    StateName(String),
    FunctionName(String),
    Number { value: f64, raw: String },
    InvalidNumber,
    String(String),
    True,
    False,
    Null,
    Assign,
    EqEq,
    NotEq,
    Gt,
    Lt,
    Ge,
    Le,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    Bang,
    Question,
    Colon,
    Dot,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) span: Span,
}

pub(super) fn lex(source: &str, start: usize, end: usize) -> Vec<Token> {
    let slice = &source[start..end];
    let bytes = slice.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    let mut previous_is_value = false;

    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }

        let token_start = index;
        match byte {
            b'"' | b'\'' => {
                let (value, next) = scan_string(slice, index);
                index = next;
                tokens.push(token(TokenKind::String(value), start, token_start, index));
                previous_is_value = true;
            }
            b'$' => {
                if index + 1 < bytes.len() && is_ident_start(bytes[index + 1]) {
                    index += 1;
                    let ident_start = index;
                    while index < bytes.len() && is_ident_continue(bytes[index]) {
                        index += 1;
                    }
                    let name = format!("${}", &slice[ident_start..index]);
                    tokens.push(token(TokenKind::StateName(name), start, token_start, index));
                    previous_is_value = true;
                } else {
                    index += 1;
                }
            }
            b'@' => {
                if index + 1 < bytes.len() && is_ident_start(bytes[index + 1]) {
                    index += 1;
                    let ident_start = index;
                    while index < bytes.len() && is_ident_continue(bytes[index]) {
                        index += 1;
                    }
                    let name = slice[ident_start..index].to_owned();
                    tokens.push(token(
                        TokenKind::FunctionName(name),
                        start,
                        token_start,
                        index,
                    ));
                    previous_is_value = true;
                } else {
                    index += 1;
                }
            }
            b'0'..=b'9' => {
                let (kind, next) = scan_number(slice, index, index + 1);
                index = next;
                previous_is_value = !matches!(kind, TokenKind::InvalidNumber);
                tokens.push(token(kind, start, token_start, index));
            }
            b'-' => {
                if index + 1 < bytes.len()
                    && bytes[index + 1].is_ascii_digit()
                    && !previous_is_value
                {
                    let (kind, next) = scan_number(slice, index, index + 1);
                    index = next;
                    previous_is_value = !matches!(kind, TokenKind::InvalidNumber);
                    tokens.push(token(kind, start, token_start, index));
                } else {
                    index += 1;
                    tokens.push(token(TokenKind::Minus, start, token_start, index));
                    previous_is_value = false;
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                index += 1;
                while index < bytes.len() && is_ident_continue(bytes[index]) {
                    index += 1;
                }
                let word = &slice[token_start..index];
                let kind = match word {
                    "true" => TokenKind::True,
                    "false" => TokenKind::False,
                    "null" => TokenKind::Null,
                    _ => TokenKind::Identifier(word.to_owned()),
                };
                previous_is_value = true;
                tokens.push(token(kind, start, token_start, index));
            }
            b'=' => {
                if index + 1 < bytes.len() && bytes[index + 1] == b'=' {
                    index += 2;
                    tokens.push(token(TokenKind::EqEq, start, token_start, index));
                } else {
                    index += 1;
                    tokens.push(token(TokenKind::Assign, start, token_start, index));
                }
                previous_is_value = false;
            }
            b'!' => {
                if index + 1 < bytes.len() && bytes[index + 1] == b'=' {
                    index += 2;
                    tokens.push(token(TokenKind::NotEq, start, token_start, index));
                } else {
                    index += 1;
                    tokens.push(token(TokenKind::Bang, start, token_start, index));
                }
                previous_is_value = false;
            }
            b'>' => {
                if index + 1 < bytes.len() && bytes[index + 1] == b'=' {
                    index += 2;
                    tokens.push(token(TokenKind::Ge, start, token_start, index));
                } else {
                    index += 1;
                    tokens.push(token(TokenKind::Gt, start, token_start, index));
                }
                previous_is_value = false;
            }
            b'<' => {
                if index + 1 < bytes.len() && bytes[index + 1] == b'=' {
                    index += 2;
                    tokens.push(token(TokenKind::Le, start, token_start, index));
                } else {
                    index += 1;
                    tokens.push(token(TokenKind::Lt, start, token_start, index));
                }
                previous_is_value = false;
            }
            b'+' => {
                index += 1;
                tokens.push(token(TokenKind::Plus, start, token_start, index));
                previous_is_value = false;
            }
            b'*' => {
                index += 1;
                tokens.push(token(TokenKind::Star, start, token_start, index));
                previous_is_value = false;
            }
            b'/' => {
                index += 1;
                tokens.push(token(TokenKind::Slash, start, token_start, index));
                previous_is_value = false;
            }
            b'%' => {
                index += 1;
                tokens.push(token(TokenKind::Percent, start, token_start, index));
                previous_is_value = false;
            }
            b'&' => {
                index += if index + 1 < bytes.len() && bytes[index + 1] == b'&' {
                    2
                } else {
                    1
                };
                tokens.push(token(TokenKind::AndAnd, start, token_start, index));
                previous_is_value = false;
            }
            b'|' => {
                index += if index + 1 < bytes.len() && bytes[index + 1] == b'|' {
                    2
                } else {
                    1
                };
                tokens.push(token(TokenKind::OrOr, start, token_start, index));
                previous_is_value = false;
            }
            b'?' => {
                index += 1;
                tokens.push(token(TokenKind::Question, start, token_start, index));
                previous_is_value = false;
            }
            b':' => {
                index += 1;
                tokens.push(token(TokenKind::Colon, start, token_start, index));
                previous_is_value = false;
            }
            b'.' => {
                index += 1;
                tokens.push(token(TokenKind::Dot, start, token_start, index));
                previous_is_value = false;
            }
            b',' => {
                index += 1;
                tokens.push(token(TokenKind::Comma, start, token_start, index));
                previous_is_value = false;
            }
            b'(' => {
                index += 1;
                tokens.push(token(TokenKind::LParen, start, token_start, index));
                previous_is_value = false;
            }
            b')' => {
                index += 1;
                tokens.push(token(TokenKind::RParen, start, token_start, index));
                previous_is_value = true;
            }
            b'[' => {
                index += 1;
                tokens.push(token(TokenKind::LBracket, start, token_start, index));
                previous_is_value = false;
            }
            b']' => {
                index += 1;
                tokens.push(token(TokenKind::RBracket, start, token_start, index));
                previous_is_value = true;
            }
            b'{' => {
                index += 1;
                tokens.push(token(TokenKind::LBrace, start, token_start, index));
                previous_is_value = false;
            }
            b'}' => {
                index += 1;
                tokens.push(token(TokenKind::RBrace, start, token_start, index));
                // language.md §1.3 excludes `}` from value tokens before `-`,
                // so `{a:1}-2` lexes `-2` as a negative number.
                previous_is_value = false;
            }
            _ => {
                let width = slice[index..].chars().next().map_or(1, char::len_utf8);
                index += width;
            }
        }
    }

    tokens
}

fn token(kind: TokenKind, base: usize, start: usize, end: usize) -> Token {
    Token {
        kind,
        span: Span::new(base + start, base + end),
    }
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn scan_number(slice: &str, token_start: usize, mut index: usize) -> (TokenKind, usize) {
    let bytes = slice.as_bytes();
    if bytes[token_start] == b'-' {
        index = token_start + 1;
    }
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index + 1 < bytes.len() && bytes[index] == b'.' && bytes[index + 1].is_ascii_digit() {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
    }
    let mut valid = true;
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        index += 1;
        if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
            index += 1;
        }
        let exponent_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exponent_start {
            valid = false;
        }
    }
    let raw = slice[token_start..index].to_owned();
    if !valid {
        return (TokenKind::InvalidNumber, index);
    }
    match raw.parse::<f64>() {
        Ok(value) if value.is_finite() => (TokenKind::Number { value, raw }, index),
        Ok(_) => (
            TokenKind::Number {
                value: f64::INFINITY,
                raw,
            },
            index,
        ),
        Err(_) => (TokenKind::InvalidNumber, index),
    }
}

fn low_surrogate_at(slice: &str, index: usize) -> Option<u32> {
    let bytes = slice.as_bytes();
    if index + 6 > bytes.len() || bytes[index] != b'\\' || bytes[index + 1] != b'u' {
        return None;
    }
    if !bytes[index + 2..index + 6]
        .iter()
        .all(u8::is_ascii_hexdigit)
    {
        return None;
    }
    let low = u32::from_str_radix(&slice[index + 2..index + 6], 16).ok()?;
    (0xDC00..=0xDFFF).contains(&low).then_some(low)
}

fn scan_string(slice: &str, start: usize) -> (String, usize) {
    let bytes = slice.as_bytes();
    let quote = bytes[start];
    let double_quoted = quote == b'"';
    let mut value = String::new();
    let mut index = start + 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == quote {
            index += 1;
            break;
        }
        if byte == b'\\' {
            if index + 1 >= bytes.len() {
                value.push('\\');
                index += 1;
                continue;
            }
            let next = bytes[index + 1];
            if double_quoted && next == b'u' {
                if index + 6 <= bytes.len()
                    && bytes[index + 2..index + 6]
                        .iter()
                        .all(u8::is_ascii_hexdigit)
                {
                    let hex = &slice[index + 2..index + 6];
                    let code = u32::from_str_radix(hex, 16).unwrap_or(0);
                    if (0xD800..=0xDBFF).contains(&code) {
                        if let Some(low) = low_surrogate_at(slice, index + 6) {
                            let scalar = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            value.push(char::from_u32(scalar).unwrap_or('\u{FFFD}'));
                            index += 12;
                            continue;
                        }
                        value.push('\u{FFFD}');
                    } else {
                        value.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    index += 6;
                    continue;
                }
                value.push('\\');
                index += 1;
                continue;
            }
            let replacement = match next {
                b'n' => Some('\n'),
                b't' => Some('\t'),
                b'\\' => Some('\\'),
                b'"' if double_quoted => Some('"'),
                b'\'' if !double_quoted => Some('\''),
                b'r' if double_quoted => Some('\r'),
                b'b' if double_quoted => Some('\u{0008}'),
                b'f' if double_quoted => Some('\u{000C}'),
                b'/' if double_quoted => Some('/'),
                _ => None,
            };
            if let Some(replacement) = replacement {
                value.push(replacement);
                index += 2;
            } else {
                let ch = slice[index + 1..].chars().next().unwrap_or('\u{FFFD}');
                value.push(ch);
                index += 1 + ch.len_utf8();
            }
            continue;
        }
        let ch = slice[index..].chars().next().unwrap_or('\u{FFFD}');
        value.push(ch);
        index += ch.len_utf8();
    }
    (value, index)
}
