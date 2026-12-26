//! Public-API tests for the stateful streaming parser and staged diagnostics.

#[allow(dead_code)]
mod common;

use common::load_validated_library;
use crabui::parser::{StreamParser, parse};

#[test]
fn stream_parser_accumulates_chunks_and_finish_equals_batch_parse() {
    let library = load_validated_library();
    let mut parser = StreamParser::new(&library);
    assert_eq!(parser.source(), "");

    let first = parser.push("root = Stack([t])\nt = Te");
    assert_eq!(parser.source(), "root = Stack([t])\nt = Te");
    assert!(
        first
            .program()
            .statements()
            .iter()
            .any(|statement| statement.name() == "root")
    );

    let second = parser.push("xt(\"A\")");
    let joined = "root = Stack([t])\nt = Text(\"A\")";
    assert_eq!(parser.source(), joined);
    assert_eq!(
        second
            .program()
            .statements()
            .iter()
            .map(|statement| statement.name())
            .collect::<Vec<_>>(),
        ["root", "t"]
    );
    assert!(!second.is_incomplete());
    assert!(!second.has_implicit_close());

    let finished = parser.finish();
    assert_eq!(finished, parse(joined, &library));
}
