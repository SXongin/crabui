//! Public-API tests for OpenUI 1.0 validation rules (`language.md` §5.4).

use crabui::Limits;
use crabui::validation::{ValidationResult, ValidationRule, validate_value};
use crabui::value::{Number, Object, Value};

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("finite test number"))
}

fn rules(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    Value::Object(object)
}

fn check(value: Value, rules: Value) -> ValidationResult {
    validate_value(&value, &rules, &Limits::default())
}

#[test]
fn required_rejects_empty_values_and_accepts_non_empty_values() {
    let required = rules([("required", Value::Bool(true))]);
    for empty in [
        Value::Null,
        Value::String(String::new()),
        Value::Array(Vec::new()),
        Value::Object(Object::new()),
    ] {
        assert_eq!(
            check(empty, required.clone()),
            ValidationResult::Fail(ValidationRule::Required)
        );
    }
    for non_empty in [
        Value::Bool(false),
        Value::Bool(true),
        number(0.0),
        Value::String(" ".to_owned()),
        Value::Array(vec![Value::Null]),
        rules([("key", Value::Null)]),
    ] {
        assert_eq!(check(non_empty, required.clone()), ValidationResult::Pass);
    }
    assert_eq!(
        ValidationResult::Pass.failed_rule(),
        None,
        "passing results carry no failing rule"
    );
    assert_eq!(
        ValidationResult::Fail(ValidationRule::Required).failed_rule(),
        Some(ValidationRule::Required)
    );
    assert_eq!(ValidationRule::Required.name(), "required");
    assert!(ValidationResult::Pass.is_valid());
    assert!(!ValidationResult::Fail(ValidationRule::Required).is_valid());
}

#[test]
fn email_checks_shape_and_skips_empty_values() {
    let email = rules([("email", Value::Bool(true))]);
    for valid in ["a@b.co", "first.last+tag@example.travel"] {
        assert_eq!(
            check(Value::String(valid.to_owned()), email.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in ["a b@c.d", "a@b", "a@b.", "@b.co", "a@@b.co", "a@b@c.d"] {
        assert_eq!(
            check(Value::String(invalid.to_owned()), email.clone()),
            ValidationResult::Fail(ValidationRule::Email),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), email.clone()),
        ValidationResult::Pass,
        "empty values skip non-required rules"
    );
    assert_eq!(
        check(number(3.0), email),
        ValidationResult::Fail(ValidationRule::Email)
    );
}

#[test]
fn url_requires_an_absolute_scheme_and_host() {
    let url = rules([("url", Value::Bool(true))]);
    for valid in [
        "https://openui.com/x",
        "http://localhost:8080/path?query=1#fragment",
        "ftp://files.example.com/archive",
        "custom+scheme://host",
        "https://[::1]/",
        "http://[2001:db8::1]:8080/x",
        "https://[::ffff:192.0.2.1]/path",
    ] {
        assert_eq!(
            check(Value::String(valid.to_owned()), url.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in [
        "openui.com",
        "https://",
        "https:///path",
        "https://exa mple.com",
        "mailto:a@b.co",
        "1http://host",
        "https://:8080/path",
        "https://[abcd]",
        "https://[gg::1]",
        "https://[1:2]",
        "https://[]",
        "https://[::1",
        "https://[::1]]",
        "https://[::1]:",
        "https://[::1]:abc",
        "http://[abcd]:8080/x",
    ] {
        assert_eq!(
            check(Value::String(invalid.to_owned()), url.clone()),
            ValidationResult::Fail(ValidationRule::Url),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), url.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(number(3.0), url),
        ValidationResult::Fail(ValidationRule::Url)
    );
}

#[test]
fn numeric_accepts_numbers_and_ecmascript_parse_float_strings() {
    let numeric = rules([("numeric", Value::Bool(true))]);
    for valid in [
        number(3.0),
        number(-0.5),
        Value::String("12abc".to_owned()),
        Value::String("  -12.5e+3 trailing".to_owned()),
        Value::String(".5".to_owned()),
        Value::String("0x10".to_owned()),
        Value::String("Infinity".to_owned()),
    ] {
        assert_eq!(
            check(valid.clone(), numeric.clone()),
            ValidationResult::Pass,
            "{valid:?}"
        );
    }
    for invalid in [
        Value::String("abc".to_owned()),
        Value::String("   ".to_owned()),
        Value::String("+".to_owned()),
        Value::String(".".to_owned()),
        Value::String("NaN".to_owned()),
        Value::Bool(true),
        Value::Array(vec![number(1.0)]),
    ] {
        assert_eq!(
            check(invalid.clone(), numeric.clone()),
            ValidationResult::Fail(ValidationRule::Numeric),
            "{invalid:?}"
        );
    }
    assert_eq!(
        check(Value::String(String::new()), numeric),
        ValidationResult::Pass
    );
}

#[test]
fn length_rules_check_strings_and_arrays_and_skip_empty_values() {
    let min_length = rules([("minLength", number(3.0))]);
    assert_eq!(
        check(Value::String("ab".to_owned()), min_length.clone()),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(Value::String("abc".to_owned()), min_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null]),
            min_length.clone()
        ),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null, Value::Null]),
            min_length.clone()
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::Array(Vec::new()), min_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(number(12.0), min_length),
        ValidationResult::Fail(ValidationRule::MinLength)
    );

    let max_length = rules([("maxLength", number(3.0))]);
    assert_eq!(
        check(Value::String("abcd".to_owned()), max_length.clone()),
        ValidationResult::Fail(ValidationRule::MaxLength)
    );
    assert_eq!(
        check(Value::String("abc".to_owned()), max_length.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            Value::Array(vec![Value::Null, Value::Null, Value::Null, Value::Null]),
            max_length.clone()
        ),
        ValidationResult::Fail(ValidationRule::MaxLength)
    );
    assert_eq!(
        check(Value::String(String::new()), max_length),
        ValidationResult::Pass
    );
}

#[test]
fn min_and_max_are_inclusive_numeric_bounds() {
    let min = rules([("min", number(5.0))]);
    assert_eq!(
        check(number(4.0), min.clone()),
        ValidationResult::Fail(ValidationRule::Min)
    );
    assert_eq!(check(number(5.0), min.clone()), ValidationResult::Pass);
    assert_eq!(check(number(6.0), min.clone()), ValidationResult::Pass);
    assert_eq!(
        check(Value::String("6".to_owned()), min.clone()),
        ValidationResult::Fail(ValidationRule::Min)
    );
    assert_eq!(
        check(number(1.0), rules([("min", number(-1.5))])),
        ValidationResult::Pass
    );

    let max = rules([("max", number(5.0))]);
    assert_eq!(check(number(5.0), max.clone()), ValidationResult::Pass);
    assert_eq!(check(number(4.0), max.clone()), ValidationResult::Pass);
    assert_eq!(
        check(number(6.0), max.clone()),
        ValidationResult::Fail(ValidationRule::Max)
    );
    assert_eq!(
        check(Value::String("4".to_owned()), max.clone()),
        ValidationResult::Fail(ValidationRule::Max)
    );
    assert_eq!(
        check(Value::String(String::new()), max),
        ValidationResult::Pass
    );
}

#[test]
fn malformed_rules_and_unknown_keys_are_ignored_safely() {
    let value = Value::String("ab".to_owned());
    assert_eq!(check(value.clone(), Value::Null), ValidationResult::Pass);
    assert_eq!(
        check(value.clone(), Value::String("required".to_owned())),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            value.clone(),
            rules([
                ("unknownRule", Value::Bool(true)),
                ("required", Value::Bool(false)),
                ("email", Value::String("true".to_owned())),
                ("url", number(1.0)),
                ("numeric", Value::Bool(false)),
                ("minLength", Value::String("3".to_owned())),
                ("maxLength", number(-1.0)),
                ("min", Value::Bool(true)),
                ("max", Value::Null),
            ])
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            value,
            rules([
                ("minLength", number(1.0)),
                ("maxLength", number(3.0)),
                ("email", Value::Bool(false)),
            ])
        ),
        ValidationResult::Pass
    );
}

#[test]
fn first_failing_rule_follows_canonical_order_not_object_order() {
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("pattern", Value::String("^x$".to_owned())),
                ("maxLength", number(1.0)),
                ("minLength", number(3.0)),
                ("numeric", Value::Bool(true)),
                ("url", Value::Bool(true)),
                ("email", Value::Bool(true)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::Email)
    );
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("maxLength", number(1.0)),
                ("minLength", number(3.0)),
                ("email", Value::Bool(false)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::MinLength)
    );
    assert_eq!(
        check(
            Value::String("ab".to_owned()),
            rules([
                ("email", Value::Bool(true)),
                ("required", Value::Bool(true)),
            ])
        ),
        ValidationResult::Fail(ValidationRule::Email),
        "required passes before the later email failure"
    );
}

#[test]
fn pattern_matches_without_flags_and_fails_invalid_patterns_safely() {
    let pattern = rules([("pattern", Value::String("^[A-Z]{2}\\d{3}$".to_owned()))]);
    assert_eq!(
        check(Value::String("AB123".to_owned()), pattern.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("ab123".to_owned()), pattern.clone()),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
    assert_eq!(
        check(Value::String(String::new()), pattern.clone()),
        ValidationResult::Pass,
        "empty values skip pattern checks, even when the pattern is usable"
    );

    let substring = rules([("pattern", Value::String("b".to_owned()))]);
    assert_eq!(
        check(Value::String("abc".to_owned()), substring.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("ac".to_owned()), substring.clone()),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let case_sensitive = rules([("pattern", Value::String("^A$".to_owned()))]);
    assert_eq!(
        check(Value::String("a".to_owned()), case_sensitive),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    for invalid_pattern in ["[", "(", "(?<=a)b", "(a)\\1"] {
        let invalid = rules([("pattern", Value::String(invalid_pattern.to_owned()))]);
        assert_eq!(
            check(Value::String("ab".to_owned()), invalid.clone()),
            ValidationResult::Fail(ValidationRule::Pattern),
            "{invalid_pattern:?}"
        );
        assert_eq!(
            check(Value::String(String::new()), invalid),
            ValidationResult::Pass,
            "empty values skip even invalid pattern rules"
        );
    }

    let malformed = rules([("pattern", Value::Bool(true))]);
    assert_eq!(
        check(Value::String("anything".to_owned()), malformed.clone()),
        ValidationResult::Pass
    );
    assert_eq!(check(number(12.0), malformed), ValidationResult::Pass);
    assert_eq!(
        check(
            Value::String("123".to_owned()),
            rules([("pattern", Value::String("^\\d+$".to_owned()))])
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        check(
            number(123.0),
            rules([("pattern", Value::String("^\\d+$".to_owned()))])
        ),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
}

#[test]
fn pattern_uses_ecmascript_compatible_classes_escapes_and_groups() {
    let digit = rules([("pattern", Value::String("^\\d+$".to_owned()))]);
    assert_eq!(
        check(Value::String("123".to_owned()), digit.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("١٢٣".to_owned()), digit),
        ValidationResult::Fail(ValidationRule::Pattern),
        "ECMAScript \\d is ASCII digits"
    );

    let word = rules([("pattern", Value::String("^\\w+$".to_owned()))]);
    assert_eq!(
        check(Value::String("abc_1".to_owned()), word.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("é".to_owned()), word),
        ValidationResult::Fail(ValidationRule::Pattern),
        "ECMAScript \\w is ASCII word characters"
    );

    let whitespace = rules([("pattern", Value::String("^\\s$".to_owned()))]);
    assert_eq!(
        check(Value::String("\u{00A0}".to_owned()), whitespace.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("x".to_owned()), whitespace),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let unicode_escape = rules([("pattern", Value::String("^\\u0041$".to_owned()))]);
    assert_eq!(
        check(Value::String("A".to_owned()), unicode_escape),
        ValidationResult::Pass
    );

    let slash = rules([("pattern", Value::String("^a\\/b$".to_owned()))]);
    assert_eq!(
        check(Value::String("a/b".to_owned()), slash),
        ValidationResult::Pass
    );

    let named_group = rules([("pattern", Value::String("^(?<word>[a-z]+)$".to_owned()))]);
    assert_eq!(
        check(Value::String("abc".to_owned()), named_group),
        ValidationResult::Pass
    );

    let dot = rules([("pattern", Value::String("^.$".to_owned()))]);
    assert_eq!(
        check(Value::String("é".to_owned()), dot.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("\n".to_owned()), dot),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
}

#[test]
fn pattern_size_limit_fails_oversized_patterns_and_zero_disables_it() {
    let small = rules([("pattern", Value::String("abcdef".to_owned()))]);
    let five_bytes = Limits::default().with_max_regex_pattern_bytes(5);
    assert_eq!(
        validate_value(&Value::String("abcdef".to_owned()), &small, &five_bytes),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
    assert_eq!(
        validate_value(
            &Value::String("abcdef".to_owned()),
            &rules([("pattern", Value::String("abcde".to_owned()))]),
            &five_bytes
        ),
        ValidationResult::Pass
    );
    let multibyte = rules([("pattern", Value::String("^é$".to_owned()))]);
    assert_eq!(
        validate_value(
            &Value::String("é".to_owned()),
            &multibyte,
            &Limits::default().with_max_regex_pattern_bytes(4)
        ),
        ValidationResult::Pass
    );
    assert_eq!(
        validate_value(
            &Value::String("é".to_owned()),
            &multibyte,
            &Limits::default().with_max_regex_pattern_bytes(3)
        ),
        ValidationResult::Fail(ValidationRule::Pattern),
        "limits are measured in UTF-8 bytes"
    );

    let long_pattern = format!("^{}$", "a".repeat(1_100));
    let long = rules([("pattern", Value::String(long_pattern))]);
    let matching = Value::String("a".repeat(1_100));
    assert_eq!(
        validate_value(&matching, &long, &Limits::default()),
        ValidationResult::Fail(ValidationRule::Pattern),
        "the default 1,024-byte limit rejects oversized patterns"
    );
    assert_eq!(
        validate_value(
            &matching,
            &long,
            &Limits::default().with_max_regex_pattern_bytes(0)
        ),
        ValidationResult::Pass,
        "0 disables the pattern-size limit"
    );
}

#[test]
fn class_shorthands_follow_ecmascript_complement_semantics() {
    let non_digit = rules([("pattern", Value::String("[\\D]".to_owned()))]);
    assert_eq!(
        check(Value::String("٣".to_owned()), non_digit.clone()),
        ValidationResult::Pass,
        "ECMAScript [\\D] matches non-ASCII digits"
    );
    assert_eq!(
        check(Value::String("5".to_owned()), non_digit),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let non_space = rules([("pattern", Value::String("[\\S]".to_owned()))]);
    assert_eq!(
        check(Value::String("\u{FEFF}".to_owned()), non_space.clone()),
        ValidationResult::Fail(ValidationRule::Pattern),
        "ECMAScript \\s includes U+FEFF, so [\\S] must not match it"
    );
    assert_eq!(
        check(Value::String("\u{0085}".to_owned()), non_space.clone()),
        ValidationResult::Pass,
        "ECMAScript \\s excludes U+0085, so [\\S] matches it"
    );
    assert_eq!(
        check(Value::String("x".to_owned()), non_space),
        ValidationResult::Pass
    );

    let non_word = rules([("pattern", Value::String("[\\W]".to_owned()))]);
    assert_eq!(
        check(Value::String("é".to_owned()), non_word.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("_".to_owned()), non_word),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let mixed = rules([("pattern", Value::String("[\\dA-F]".to_owned()))]);
    assert_eq!(
        check(Value::String("5".to_owned()), mixed.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("B".to_owned()), mixed.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("G".to_owned()), mixed),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let only_ascii_digits = rules([("pattern", Value::String("[^\\D]".to_owned()))]);
    assert_eq!(
        check(Value::String("5".to_owned()), only_ascii_digits.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("٣".to_owned()), only_ascii_digits),
        ValidationResult::Fail(ValidationRule::Pattern),
        "negating [\\D] yields ASCII digits"
    );
}

#[test]
fn class_literals_and_rust_only_syntax_do_not_take_rust_meaning() {
    let literal_open = rules([("pattern", Value::String("[[]".to_owned()))]);
    assert_eq!(
        check(Value::String("[".to_owned()), literal_open.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("a".to_owned()), literal_open),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let nested = rules([("pattern", Value::String("[[a]]".to_owned()))]);
    assert_eq!(
        check(Value::String("[]".to_owned()), nested.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("a]".to_owned()), nested.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("a".to_owned()), nested),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let posix_looking = rules([("pattern", Value::String("[[:alpha:]]".to_owned()))]);
    assert_eq!(
        check(Value::String("[]".to_owned()), posix_looking.clone()),
        ValidationResult::Pass,
        "ECMAScript reads nesting [ and first ] as class syntax, not POSIX"
    );
    assert_eq!(
        check(Value::String("a]".to_owned()), posix_looking.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("a".to_owned()), posix_looking),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let double_hyphen = rules([("pattern", Value::String("[a--b]".to_owned()))]);
    for valid in ["a", "-", "b"] {
        assert_eq!(
            check(Value::String(valid.to_owned()), double_hyphen.clone()),
            ValidationResult::Pass,
            "{valid:?} must match ECMAScript [a--b]"
        );
    }
    assert_eq!(
        check(Value::String("c".to_owned()), double_hyphen),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let double_ampersand = rules([("pattern", Value::String("[a&&b]".to_owned()))]);
    for valid in ["a", "&", "b"] {
        assert_eq!(
            check(Value::String(valid.to_owned()), double_ampersand.clone()),
            ValidationResult::Pass,
            "{valid:?} must match ECMAScript [a&&b]"
        );
    }
    assert_eq!(
        check(Value::String("c".to_owned()), double_ampersand),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let double_tilde = rules([("pattern", Value::String("[a~~b]".to_owned()))]);
    for valid in ["a", "~", "b"] {
        assert_eq!(
            check(Value::String(valid.to_owned()), double_tilde.clone()),
            ValidationResult::Pass,
            "{valid:?} must match ECMAScript [a~~b]"
        );
    }
    assert_eq!(
        check(Value::String("c".to_owned()), double_tilde),
        ValidationResult::Fail(ValidationRule::Pattern)
    );

    let outside_close = rules([("pattern", Value::String("a]b".to_owned()))]);
    assert_eq!(
        check(Value::String("a]b".to_owned()), outside_close),
        ValidationResult::Pass
    );
}

#[test]
fn word_boundaries_use_ecmascript_ascii_word_set() {
    let boundary_before_e_acute = rules([("pattern", Value::String("\\bé".to_owned()))]);
    assert_eq!(
        check(
            Value::String("é".to_owned()),
            boundary_before_e_acute.clone()
        ),
        ValidationResult::Fail(ValidationRule::Pattern),
        "there is no \\b before a non-word character at start"
    );
    assert_eq!(
        check(
            Value::String("xé".to_owned()),
            boundary_before_e_acute.clone()
        ),
        ValidationResult::Pass,
        "there is an ASCII \\b between x and é"
    );

    let non_boundary_before_x = rules([("pattern", Value::String("\\Bx".to_owned()))]);
    assert_eq!(
        check(
            Value::String("éx".to_owned()),
            non_boundary_before_x.clone()
        ),
        ValidationResult::Fail(ValidationRule::Pattern),
        "é is not an ASCII word character, so a boundary precedes x"
    );
    assert_eq!(
        check(Value::String("ax".to_owned()), non_boundary_before_x),
        ValidationResult::Pass,
        "there is no ASCII word boundary between a and x"
    );

    let ascii_word = rules([("pattern", Value::String("\\bword\\b".to_owned()))]);
    assert_eq!(
        check(Value::String("word".to_owned()), ascii_word.clone()),
        ValidationResult::Pass
    );
    assert_eq!(
        check(Value::String("sword".to_owned()), ascii_word),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
}

#[test]
fn unsupported_and_ambiguous_pattern_constructs_fail_field_safely() {
    for pattern in [
        "(?i)abc",
        "(?s:abc)",
        "(?m)^a$",
        "(?x)a b",
        "(?-i)a",
        "(?P<named>a)",
    ] {
        let unsupported = rules([("pattern", Value::String(pattern.to_owned()))]);
        assert_eq!(
            check(Value::String("a".to_owned()), unsupported),
            ValidationResult::Fail(ValidationRule::Pattern),
            "{pattern:?} must not silently take Rust meaning"
        );
    }

    let non_capturing = rules([("pattern", Value::String("(?:abc)".to_owned()))]);
    assert_eq!(
        check(Value::String("abc".to_owned()), non_capturing),
        ValidationResult::Pass
    );

    let brace_hex = rules([("pattern", Value::String("\\x{41}".to_owned()))]);
    assert_eq!(
        check(Value::String("A".to_owned()), brace_hex),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
    let short_hex = rules([("pattern", Value::String("\\x4".to_owned()))]);
    assert_eq!(
        check(Value::String("A".to_owned()), short_hex),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
    let bad_hex = rules([("pattern", Value::String("\\xZZ".to_owned()))]);
    assert_eq!(
        check(Value::String("A".to_owned()), bad_hex),
        ValidationResult::Fail(ValidationRule::Pattern)
    );
    let two_digit_hex = rules([("pattern", Value::String("\\x41".to_owned()))]);
    assert_eq!(
        check(Value::String("A".to_owned()), two_digit_hex),
        ValidationResult::Pass
    );
    let hex_range = rules([("pattern", Value::String("[\\x41-\\x5A]".to_owned()))]);
    assert_eq!(
        check(Value::String("B".to_owned()), hex_range),
        ValidationResult::Pass
    );

    for pattern in ["[\\d-x]", "[\\d-a]", "[a-\\d]", "[\\w-z]", "[x-\\S]"] {
        let class_range = rules([("pattern", Value::String(pattern.to_owned()))]);
        assert_eq!(
            check(Value::String("a".to_owned()), class_range),
            ValidationResult::Fail(ValidationRule::Pattern),
            "{pattern:?} must fail safely instead of compiling a different range"
        );
    }
}

#[test]
fn ecmascript_whitespace_excludes_u0085_for_email_and_numeric() {
    let email = rules([("email", Value::Bool(true))]);
    assert_eq!(
        check(Value::String("a\u{0085}@b.co".to_owned()), email.clone()),
        ValidationResult::Pass,
        "U+0085 is not ECMAScript whitespace in the email shape regex"
    );
    assert_eq!(
        check(Value::String("a\u{00A0}@b.co".to_owned()), email),
        ValidationResult::Fail(ValidationRule::Email),
        "U+00A0 is ECMAScript whitespace"
    );

    let numeric = rules([("numeric", Value::Bool(true))]);
    assert_eq!(
        check(Value::String(" \u{0085}12".to_owned()), numeric.clone()),
        ValidationResult::Fail(ValidationRule::Numeric),
        "parseFloat does not trim U+0085"
    );
    assert_eq!(
        check(Value::String(" \u{FEFF}12".to_owned()), numeric),
        ValidationResult::Pass,
        "parseFloat trims ECMAScript whitespace including FEFF"
    );
}

#[test]
fn canonical_rules_are_exposed_in_spec_order() {
    assert_eq!(
        ValidationRule::ALL.map(ValidationRule::name),
        [
            "required",
            "email",
            "url",
            "numeric",
            "minLength",
            "maxLength",
            "min",
            "max",
            "pattern",
        ]
    );
}
