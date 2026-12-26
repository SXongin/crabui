//! Public-API tests for the OpenUI 1.0 message protocol (`prompt.md` §7).

use crabui::message::{Message, build_message, parse_message};

fn plain(content: &str) -> Message {
    Message {
        content: content.to_owned(),
        context: None,
        attributes: Vec::new(),
        ended: false,
    }
}

fn with_context(content: &str, context: &str, attrs: &[(&str, &str)], ended: bool) -> Message {
    Message {
        content: content.to_owned(),
        context: Some(context.to_owned()),
        attributes: attrs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
        ended,
    }
}

fn assert_parsed(input: &str, expected: Message) {
    assert_eq!(parse_message(input), expected, "input: {input:?}");
}

#[test]
fn parses_content_markers_and_body_boundaries() {
    let cases = [
        ("", plain("")),
        ("hello\r\nworld\n", plain("hello\r\nworld\n")),
        ("]]>openui:content\nroot = A()", plain("root = A()")),
        ("]]>openui:content\nroot = A()\n", plain("root = A()\n")),
        ("]]>openui:content\n", plain("")),
        ("]]>openui:content\n\n", plain("\n")),
        ("]]>openui:content\n\nroot = A()\n", plain("\nroot = A()\n")),
        (
            "]]>openui:content\nroot = A()\n]]>openui:end",
            Message {
                content: "root = A()".to_owned(),
                context: None,
                attributes: Vec::new(),
                ended: true,
            },
        ),
    ];
    for (input, expected) in cases {
        assert_parsed(input, expected);
    }
}

#[test]
fn parses_and_decodes_ordered_content_attributes() {
    assert_parsed(
        concat!(
            "]]>openui:content?library=support%401.2.0&flag&note=a+b&bad=%ZZ",
            "&partial=%2&utf=%C3%A9&invalid_utf=%FF&raw=support@1.2.0\nbody"
        ),
        Message {
            content: "body".to_owned(),
            context: None,
            attributes: vec![
                ("library".to_owned(), "support@1.2.0".to_owned()),
                ("flag".to_owned(), String::new()),
                ("note".to_owned(), "a b".to_owned()),
                ("bad".to_owned(), "%ZZ".to_owned()),
                ("partial".to_owned(), "%2".to_owned()),
                ("utf".to_owned(), "é".to_owned()),
                ("invalid_utf".to_owned(), "\u{FFFD}".to_owned()),
                ("raw".to_owned(), "support@1.2.0".to_owned()),
            ],
            ended: false,
        },
    );

    assert_parsed(
        "]]>openui:content?b=2&a=1&b=3&a=1%262\nbody",
        Message {
            content: "body".to_owned(),
            context: None,
            attributes: vec![
                ("b".to_owned(), "2".to_owned()),
                ("a".to_owned(), "1".to_owned()),
                ("b".to_owned(), "3".to_owned()),
                ("a".to_owned(), "1&2".to_owned()),
            ],
            ended: false,
        },
    );

    for input in [
        "]]>openui:content?\nbody",
        "]]>openui:content?&&\nbody",
        "]]>openui:content?=\nbody",
        "]]>openui:content?k=v\nbody",
    ] {
        let parsed = parse_message(input);
        assert_eq!(parsed.content, "body", "input: {input:?}");
    }
    assert_eq!(
        parse_message("]]>openui:content?=value&&\nbody").attributes,
        vec![(String::new(), "value".to_owned())]
    );
}

#[test]
fn last_content_wins_and_ignores_earlier_attempts() {
    let input = concat!(
        "preamble\n",
        "]]>openui:context\n{\"old\":1}\n",
        "]]>openui:end\n",
        "]]>openui:content?first=1\nattempt1\n",
        "]]>openui:context\n{\"mid\":2}\n",
        "]]>openui:end\n",
        "]]>openui:content?second=2\nattempt2"
    );
    assert_parsed(
        input,
        Message {
            content: "attempt2".to_owned(),
            context: None,
            attributes: vec![("second".to_owned(), "2".to_owned())],
            ended: false,
        },
    );

    assert_parsed(
        concat!(
            "]]>openui:content\nold\n",
            "]]>openui:context\noldctx\n",
            "]]>openui:content?v=3\nnew"
        ),
        Message {
            content: "new".to_owned(),
            context: None,
            attributes: vec![("v".to_owned(), "3".to_owned())],
            ended: false,
        },
    );
}

#[test]
fn preamble_is_content_only_without_a_content_marker() {
    assert_parsed(
        "hello\nworld\n]]>openui:context\nctx",
        with_context("hello\nworld", "ctx", &[], false),
    );
    assert_parsed("hello\nworld\n", plain("hello\nworld\n"));
    assert_parsed(
        "]]>openui:context\nctx",
        with_context("", "ctx", &[], false),
    );
    assert_parsed("hello\n]]>openui:future\nsecret\n", plain("hello"));
    assert_parsed("preamble\n]]>openui:content\nbody", plain("body"));
}

#[test]
fn unknown_kinds_and_context_rules() {
    assert_parsed(
        concat!(
            "]]>openui:content\nkeep\n",
            "]]>openui:future?x=1\nsecret\nmore\n",
            "]]>openui:context\nctx"
        ),
        with_context("keep", "ctx", &[], false),
    );
    assert_parsed(
        "]]>openui:unknown\nx\n]]>openui:content\nreal",
        plain("real"),
    );
    assert_parsed(
        concat!(
            "]]>openui:content\nbody\n",
            "]]>openui:context\nfirst\n",
            "]]>openui:context\n{\"a\":1}\n"
        ),
        with_context("body", "{\"a\":1}\n", &[], false),
    );
}

#[test]
fn end_semantics_and_text_after_end() {
    assert_parsed(
        "]]>openui:content\nhello\n]]>openui:end\nworld",
        Message {
            content: "hello\nworld".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
    );
    assert_parsed(
        "]]>openui:content\nhello\n]]>openui:end\n",
        Message {
            content: "hello".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
    );
    assert_parsed(
        "]]>openui:content\nhello\n]]>openui:end",
        Message {
            content: "hello".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
    );
    assert_parsed(
        concat!(
            "]]>openui:context\n{\"$x\":1}\n",
            "]]>openui:end\n",
            "]]>openui:content\nroot = A()"
        ),
        plain("root = A()"),
    );
    assert_parsed(
        "]]>openui:content\nbody\n]]>openui:end?ignored=1",
        Message {
            content: "body".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
    );
    assert_parsed(
        "hello\n]]>openui:end",
        Message {
            content: "hello".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
    );
    assert_parsed(
        "]]>openui:end",
        Message {
            content: String::new(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
    );
    assert_parsed(
        "]]>openui:content\n]]>openui:end",
        Message {
            content: String::new(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
    );
}

#[test]
fn crlf_and_lf_line_endings_are_excluded_before_markers() {
    assert_parsed(
        concat!(
            "]]>openui:content\r\n",
            "a\r\nb\r\n",
            "]]>openui:context\r\n",
            "ctx\r\n",
            "]]>openui:end\r\n"
        ),
        with_context("a\r\nb", "ctx", &[], true),
    );

    assert_parsed(
        concat!(
            "]]>openui:content\n",
            "a\nb\n",
            "]]>openui:context\n",
            "ctx\n",
            "]]>openui:end\n"
        ),
        with_context("a\nb", "ctx", &[], true),
    );
}

#[test]
fn mid_line_content_marker_starts_a_new_line() {
    assert_parsed(
        concat!(
            "]]>openui:content\n",
            "root = A(\"Broken]]>openui:content?v=2\n",
            "root = B()\n",
            "]]>openui:end"
        ),
        Message {
            content: "root = B()".to_owned(),
            context: None,
            attributes: vec![("v".to_owned(), "2".to_owned())],
            ended: true,
        },
    );
    assert_parsed("cut]]>openui:content\nbody", plain("body"));
    assert_parsed("abc]]>openui:content", plain(""));
    assert_parsed("]]>openui:Bad]]>openui:content\nbody", plain("body"));
    assert_parsed(
        "not]]>openui:contentx\nbody",
        plain("not]]>openui:contentx\nbody"),
    );
    assert_parsed("not]]>openui:content !", plain("not]]>openui:content !"));
    assert_parsed(
        concat!(
            "line ]]>openui:end\n",
            "line2 ]]>openui:context\n",
            "line3 ]]>openui:unknown"
        ),
        plain(concat!(
            "line ]]>openui:end\n",
            "line2 ]]>openui:context\n",
            "line3 ]]>openui:unknown"
        )),
    );
}

#[test]
fn marker_kinds_must_be_lowercase_letters() {
    for input in [
        "]]>openui:Content\nbody",
        "]]>openui:con1tent\nbody",
        "]]>openui:\nbody",
        "]]>openui\nbody",
        " ]]>openui:end\nbody",
    ] {
        assert_parsed(input, plain(input));
    }
}

#[test]
fn builds_content_marker_attributes_context_and_end() {
    let message = Message {
        content: "root = Card([title])\ntitle = TextContent(\"Order\")".to_owned(),
        context: Some("{\"formState\":{}}".to_owned()),
        attributes: vec![
            ("library".to_owned(), "support@1.2.0".to_owned()),
            ("note".to_owned(), "a b!".to_owned()),
        ],
        ended: true,
    };
    let built = build_message(&message);
    assert_eq!(
        built,
        concat!(
            "]]>openui:content?library=support%401.2.0&note=a+b%21\n",
            "root = Card([title])\ntitle = TextContent(\"Order\")\n",
            "]]>openui:context\n",
            "{\"formState\":{}}\n",
            "]]>openui:end"
        )
    );
    assert_eq!(parse_message(&built), message);

    assert_eq!(
        build_message(&Message {
            content: "root = A()".to_owned(),
            ..Message::default()
        }),
        "]]>openui:content\nroot = A()"
    );
    assert_eq!(build_message(&Message::default()), "]]>openui:content\n");
    assert_eq!(
        parse_message(&build_message(&Message::default())),
        Message::default()
    );
}

#[test]
fn attributes_encode_and_decode_as_urlencoded_pairs() {
    assert_eq!(
        parse_message("]]>openui:content?library=support@1.2.0\nroot = A()").attributes,
        vec![("library".to_owned(), "support@1.2.0".to_owned())]
    );
    let encoded = build_message(&Message {
        content: "root = A()".to_owned(),
        attributes: vec![
            ("library".to_owned(), "support@1.2.0".to_owned()),
            ("a b".to_owned(), "x+y@:/?&=".to_owned()),
            ("keep".to_owned(), "*-._".to_owned()),
            ("empty".to_owned(), String::new()),
            (String::new(), "bare-key".to_owned()),
        ],
        ..Message::default()
    });
    assert!(encoded.starts_with(concat!(
        "]]>openui:content?library=support%401.2.0",
        "&a+b=x%2By%40%3A%2F%3F%26%3D",
        "&keep=*-._",
        "&empty=",
        "&=bare-key\n"
    )));
    let reparsed = parse_message(&encoded);
    assert_eq!(
        reparsed.attributes,
        vec![
            ("library".to_owned(), "support@1.2.0".to_owned()),
            ("a b".to_owned(), "x+y@:/?&=".to_owned()),
            ("keep".to_owned(), "*-._".to_owned()),
            ("empty".to_owned(), String::new()),
            (String::new(), "bare-key".to_owned()),
        ]
    );
}

#[test]
fn build_parse_roundtrips_marker_safe_messages() {
    let cases = [
        Message {
            content: String::new(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
        Message {
            content: String::new(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
        Message {
            content: "\n".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
        Message {
            content: "a\n".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
        Message {
            content: "a\n\n".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: true,
        },
        Message {
            content: "a\r\nb\r\n".to_owned(),
            context: None,
            attributes: Vec::new(),
            ended: false,
        },
        Message {
            content: "title = TextContent(\"a ]]>openui:end\")".to_owned(),
            context: Some(String::new()),
            attributes: Vec::new(),
            ended: true,
        },
        Message {
            content: "body".to_owned(),
            context: Some("ctx\n".to_owned()),
            attributes: vec![
                ("library".to_owned(), "support@1.2.0".to_owned()),
                ("dup".to_owned(), "1".to_owned()),
                ("dup".to_owned(), "2".to_owned()),
            ],
            ended: true,
        },
        Message {
            content: "body\r\nline".to_owned(),
            context: Some("a\r\nb\r\n".to_owned()),
            attributes: Vec::new(),
            ended: false,
        },
        Message {
            content: "\nbody".to_owned(),
            context: Some("\n".to_owned()),
            attributes: vec![("flag".to_owned(), String::new())],
            ended: true,
        },
    ];
    for message in cases {
        let built = build_message(&message);
        assert_eq!(parse_message(&built), message, "built message: {built:?}");
    }
}

#[test]
fn crate_root_reexports_message_api() {
    let message: Message = crabui::message::parse_message("plain");
    assert_eq!(message.content, "plain");
    let built: String = crabui::build_message(&message);
    assert_eq!(built, "]]>openui:content\nplain");
    assert_eq!(
        crabui::parse_message(&built),
        Message {
            content: "plain".to_owned(),
            ..Message::default()
        }
    );
}
