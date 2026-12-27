//! Named tests for every Feishu-specific deviation in issue #17.
//!
//! Each test proves one deliberate behavior from
//! [issue #17](https://github.com/SXongin/crabui/issues/17) and links to
//! [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md)
//! where the behavior could otherwise look like a bug or a regression from the
//! first-party TypeScript reference.

#[allow(dead_code)]
mod common;

use crabui_channel_feishu::{
    Command, DiagnosticSource, FeishuCard, FeishuChannel, FeishuConfig, FormSpec, Interaction,
    MessageRecord, Number, Object, RenderResult, Value, decode_card_action, validate_feishu,
};
use serde_json::{Value as JsonValue, json};

fn channel() -> FeishuChannel {
    FeishuChannel::new(FeishuConfig::default()).expect("channel constructs")
}

fn render(source: &str) -> RenderResult {
    channel().open_ready(&MessageRecord::new(source)).1
}

fn render_session(source: &str) -> (crabui_channel_feishu::FeishuSession, RenderResult) {
    channel().open_ready(&MessageRecord::new(source))
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).expect("finite"))
}

fn patch(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn has_render_error(result: &RenderResult) -> bool {
    result
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.code() == "render-error")
}

fn has_runtime_error(result: &RenderResult) -> bool {
    result.diagnostics.iter().any(|diagnostic| {
        diagnostic.source() == DiagnosticSource::Runtime && diagnostic.code() == "runtime-error"
    })
}

fn neutral_fallback(result: &RenderResult) {
    assert_eq!(result.card.fallback_text(), "…");
    assert_eq!(
        result.card.as_json()["body"]["elements"],
        json!([{"tag": "markdown", "content": "…"}])
    );
    assert_eq!(result.card.as_json()["schema"], "2.0");
}

// --- issue #17: Strict Feishu callback decoding ---------------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// malformed Feishu callbacks return a deterministic `CallbackError`; an
/// `actionId` must parse as an `InstancePath`. The TS reference decoder
/// returns an empty interaction instead.
#[test]
fn deviation_strict_callback_error_rejects_malformed_payloads() {
    let cases: Vec<(JsonValue, &str, &str)> = vec![
        (
            json!([]),
            "payload-not-object",
            "callback payload must be a JSON object",
        ),
        (
            json!("not-an-object"),
            "payload-not-object",
            "callback payload must be a JSON object",
        ),
        (
            json!({}),
            "missing-action",
            "callback payload is missing an action object",
        ),
        (
            json!({"event": {"token": "t"}}),
            "missing-action",
            "callback payload is missing an action object",
        ),
        (
            json!({"action": 7}),
            "invalid-action",
            "callback action must be a JSON object",
        ),
        (
            json!({"action": {}}),
            "unrecognized-action",
            "callback action does not match a supported button, select, input, or form shape",
        ),
        (
            json!({"action": {"value": 7}}),
            "unrecognized-action",
            "callback action does not match a supported button, select, input, or form shape",
        ),
        (
            json!({"action": {"value": {"actionId": 7}}}),
            "non-string-action-id",
            "callback actionId must be a string",
        ),
        (
            json!({"action": {"value": ""}}),
            "invalid-action-id",
            "callback actionId \"\" is not a valid instance path",
        ),
        (
            json!({"action": {"value": {"actionId": ""}, "option": "web"}}),
            "invalid-action-id",
            "callback actionId \"\" is not a valid instance path",
        ),
        (
            json!({"action": {"form_value": "not-an-object", "name": "frm"}}),
            "invalid-form-value",
            "form_value must be a JSON object",
        ),
        (
            json!({"action": {"form_value": {}, "name": ""}}),
            "invalid-form-id",
            "form submit callback id \"\" is not a valid instance path",
        ),
    ];

    for (payload, code, message) in cases {
        let first = decode_card_action(&payload, &[]).expect_err("malformed callback must fail");
        let second = decode_card_action(&payload, &[]).expect_err("malformed callback must fail");
        assert_eq!(first, second, "CallbackError must be deterministic");
        assert_eq!(first.code(), code);
        assert_eq!(first.message(), message);
        assert_eq!(first.to_string(), format!("{code}: {message}"));
        assert!(format!("{first:?}").contains(code));
        let error: &dyn std::error::Error = &first;
        assert!(!error.to_string().is_empty());
    }

    // Marker collisions and missing action ids are also errors rather than a
    // silently empty interaction.
    for payload in [
        json!({"action": {"value": {"actionId": "inc"}, "option": "web", "input_value": "x"}}),
        json!({"action": {"value": {"kind": "number"}}}),
        json!({"action": {"input_value": "5"}}),
        json!({"action": {"option": "web"}}),
    ] {
        assert!(
            decode_card_action(&payload, &[]).is_err(),
            "payload should fail strictly: {payload}"
        );
    }
}

// --- issue #17: Field-name FormSpec-filtered patches ----------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// form patches stay keyed by field names without `$`, are filtered and
/// numeric-coerced against a matching `FormSpec`, and never merge a synthetic
/// `$variable` patch into `$state`.
#[test]
fn deviation_form_patches_are_field_name_keyed_and_form_spec_filtered() {
    let source = r#"$title = ""
$points = 3
$team = "core"
$saved = "no"
root = Root([frm, status])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes")]))
status = Section("Saved: " + $saved + " · Points: " + $points)
"#;
    let (mut session, opened) = render_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert_eq!(opened.forms.len(), 1);
    let forms: &[FormSpec] = &opened.forms;
    let form_id = forms[0].instance_path().as_str().to_owned();

    let decoded = decode_card_action(
        &json!({
            "event": {
                "action": {
                    "value": {"actionId": form_id},
                    "form_value": {
                        "title": "Login bug",
                        "points": "1,234.5",
                        "team": "web",
                        "unknown": "dropped",
                        "$title": "dollar key dropped"
                    }
                }
            }
        }),
        forms,
    )
    .expect("matching form submit decodes");
    let patch = decoded.patch.as_ref().expect("patch present");
    assert_eq!(
        patch.keys().collect::<Vec<_>>(),
        ["title", "points", "team"],
        "only declared field-name keys remain"
    );
    assert_eq!(patch.get("title"), Some(&string("Login bug")));
    assert_eq!(patch.get("points"), Some(&number(1234.5)));
    assert_eq!(patch.get("team"), Some(&string("web")));
    assert!(!patch.contains_key("$title"));
    assert!(!patch.contains_key("unknown"));

    // Invalid and non-finite numeric values are dropped so the current field
    // value survives when the patch is applied.
    let overflow = "9".repeat(400);
    for raw_points in ["not-a-number", overflow.as_str()] {
        let invalid = decode_card_action(
            &json!({
                "action": {
                    "name": form_id,
                    "form_value": {
                        "title": "Draft",
                        "points": raw_points,
                        "team": "web"
                    }
                }
            }),
            forms,
        )
        .expect("invalid numeric form submit still decodes");
        let invalid_patch = invalid.patch.expect("patch present");
        assert!(!invalid_patch.contains_key("points"));
        assert_eq!(invalid_patch.get("title"), Some(&string("Draft")));
    }

    // Without a matching FormSpec, field names pass through without coercion
    // (and without `$` keys).
    let unmatched = decode_card_action(
        &json!({
            "action": {
                "name": "other",
                "form_value": {"title": "bubu", "points": "5", "team": "web", "extra": 1}
            }
        }),
        forms,
    )
    .expect("unmatched form submit decodes");
    let unmatched_patch = unmatched.patch.expect("patch present");
    assert_eq!(unmatched_patch.get("points"), Some(&string("5")));
    assert_eq!(unmatched_patch.get("extra"), Some(&number(1.0)));
    assert!(unmatched_patch.keys().all(|key| !key.starts_with('$')));

    // Absent form_value never fabricates a patch: a value-bearing button
    // callback remains action-only.
    let absent = decode_card_action(
        &json!({"action": {"value": {"actionId": form_id}, "name": form_id}}),
        forms,
    )
    .expect("form-shaped callback without form_value decodes as a button");
    assert_eq!(absent.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(absent.value, None);
    assert_eq!(absent.patch, None);

    // Applying the filtered field-name patch updates state and runs the form
    // action through core `SubmitForm`.
    let applied = session.apply_interaction(decoded);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("Login bug"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(1234.5))
    );
    assert_eq!(
        session.snapshot().state().get("$team"),
        Some(&string("web"))
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert!(session.snapshot().state().get("$unknown").is_none());
}

// --- issue #17: Implicit-closing streaming previews -----------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// every `push_source` renders the core Streaming snapshot with implicit
/// closing and suppressed pending diagnostics, without a last-newline cut and
/// without any async/timer helper in the crate; the host owns debounce.
#[test]
fn deviation_streaming_previews_use_implicit_closing_snapshots() {
    let channel = channel();
    let (mut session, initial) = channel.open_streaming();
    assert!(initial.effects.is_empty());
    assert!(initial.events.is_empty());

    // No newline at all: the pending tail still renders.
    let first = session.push_source("root = Root([s, invalid])\ns = Section(\"hel");
    assert_eq!(
        first.card.as_json()["body"]["elements"][0]["content"],
        "hel"
    );
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    assert!(first.effects.is_empty());
    assert!(first.events.is_empty());

    // Pending tail closes implicitly across chunks while pending diagnostics
    // stay suppressed.
    let second = session.push_source("lo\")\ninvalid = Section(123)");
    assert_eq!(
        second.card.as_json()["body"]["elements"][0]["content"],
        "hello"
    );
    assert!(second.diagnostics.is_empty(), "{:?}", second.diagnostics);
    assert!(second.effects.is_empty());
    assert!(second.events.is_empty());
    assert!(session.snapshot().diagnostics().is_empty());

    // Streaming previews reject interactions and commands without side
    // effects instead of running timers or emitting effects.
    let before = session.snapshot().clone();
    let before_record = session.record();
    let before_card = second.card.clone();
    let rejected = session.apply_action("root.children[0]");
    assert_eq!(rejected.card, before_card);
    assert_eq!(rejected.record, before_record);
    assert!(rejected.effects.is_empty());
    assert!(rejected.events.is_empty());
    assert!(has_runtime_error(&rejected));
    assert_eq!(session.snapshot(), &before);

    // The Ready finish reports the real pending diagnostic.
    let finished = session.finish_source();
    assert!(
        finished
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "type-mismatch"),
        "{:?}",
        finished.diagnostics
    );
}

// --- issue #17: Silent caps and neutral copy ------------------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// renderer caps apply silently without diagnostics, empty body/fallback use
/// the neutral `…` placeholder, and the channel never emits a hardcoded
/// English error card; the host owns user-facing error copy.
#[test]
fn deviation_renderer_caps_silently_and_uses_neutral_copy() {
    // Fields cap: five columns, no diagnostic.
    let six_fields = (1..=6)
        .map(|index| format!("Field(\"F{index}\", \"{index}\")"))
        .collect::<Vec<_>>()
        .join(", ");
    let fields = render(&format!("root = Root([Fields([{six_fields}])])"));
    assert!(fields.diagnostics.is_empty(), "{:?}", fields.diagnostics);
    assert_eq!(
        fields.card.as_json()["body"]["elements"][0]["columns"]
            .as_array()
            .expect("columns")
            .len(),
        5
    );

    // Table page_size clamp and empty body fallback are silent.
    let rows = (0..12)
        .map(|index| format!("[\"r{index}\"]"))
        .collect::<Vec<_>>()
        .join(", ");
    let table = render(&format!("root = Root([Table([\"H\"], [{rows}])])"));
    assert!(table.diagnostics.is_empty(), "{:?}", table.diagnostics);
    assert_eq!(table.card.as_json()["body"]["elements"][0]["page_size"], 10);

    let empty_table = render("root = Root([Table([\"H\"], [])])");
    assert!(
        empty_table.diagnostics.is_empty(),
        "{:?}",
        empty_table.diagnostics
    );
    assert_eq!(
        empty_table.card.as_json()["body"]["elements"][0]["page_size"],
        1
    );

    // Body cap: 200 elements, no diagnostic.
    let sections = (0..205)
        .map(|index| format!("Section(\"line {index}\")"))
        .collect::<Vec<_>>()
        .join(", ");
    let body = render(&format!("root = Root([{sections}])"));
    assert!(body.diagnostics.is_empty(), "{:?}", body.diagnostics);
    assert_eq!(
        body.card.as_json()["body"]["elements"]
            .as_array()
            .expect("elements")
            .len(),
        200
    );

    // Empty body uses neutral `…` markdown and fallback text.
    let empty = render("root = Root([])");
    assert!(empty.diagnostics.is_empty(), "{:?}", empty.diagnostics);
    neutral_fallback(&empty);
    assert!(validate_feishu(&empty.card).is_ok());

    // Unparseable source reports diagnostics but ships the neutral card, never
    // a hardcoded English error card.
    let invalid = render("this is not openui-lang");
    assert!(!invalid.diagnostics.is_empty());
    neutral_fallback(&invalid);
    let card_text = invalid.card.as_json().to_string();
    assert!(!card_text.contains("Could not render"));
    assert!(!invalid.card.fallback_text().contains("Could not render"));
    assert!(validate_feishu(&invalid.card).is_ok());
}

// --- issue #17: Name-collision fallback card ------------------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// generated Feishu `name` collisions return the neutral `…` fallback card
/// plus a one-shot `render-error` diagnostic instead of emitting duplicate
/// names like the TS reference.
#[test]
fn deviation_name_collisions_return_neutral_fallback_with_render_error() {
    let duplicate_variable = r#"$x = ""
a = TextInput("A", $x)
b = TextInput("B", $x)
root = Root([a, b])
"#;
    let collision = render(duplicate_variable);
    neutral_fallback(&collision);
    assert!(has_render_error(&collision), "{:?}", collision.diagnostics);
    assert_eq!(
        collision
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code() == "render-error")
            .count(),
        1
    );
    assert_eq!(collision.diagnostics[0].source(), DiagnosticSource::Runtime);
    assert!(validate_feishu(&collision.card).is_ok());

    // Component path equal to a field/form name is also a collision.
    let path_collision = r#"$root = ""
root = Form("Title", "Submit", [TextInput("Field", $root)])
"#;
    let collision = render(path_collision);
    neutral_fallback(&collision);
    assert!(has_render_error(&collision), "{:?}", collision.diagnostics);

    // The render-error is one-shot: it is not stored in the snapshot
    // diagnostics and does not persist into later renders.
    let (session, opened) = render_session(duplicate_variable);
    neutral_fallback(&opened);
    assert!(has_render_error(&opened));
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != "render-error"),
        "{:?}",
        session.snapshot().diagnostics()
    );
}

// --- issue #17: Full structural validator ---------------------------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// `validate_feishu` is a full structural validator (the TS prototype has no
/// validator beyond test assertions), with deterministic ordered issues.
#[test]
fn deviation_validate_feishu_is_full_structural_validator() {
    let valid = json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {"elements": [{"tag": "markdown", "content": "ok"}]}
    });
    assert!(validate_feishu(&FeishuCard::from_json(valid)).is_ok());

    let body = |elements: JsonValue| {
        json!({
            "schema": "2.0",
            "config": {"update_multi": true},
            "body": {"elements": elements}
        })
    };
    let table = |page_size: i64, rows: JsonValue| {
        body(json!([{
            "tag": "table",
            "page_size": page_size,
            "columns": [{"name": "c0"}],
            "rows": rows
        }]))
    };
    let large_markdown = body(json!([{
        "tag": "markdown",
        "content": "x".repeat(30_000)
    }]));

    let cases: Vec<(JsonValue, &str)> = vec![
        (json!([]), "envelope"),
        (json!({"schema": "1.0", "body": {"elements": []}}), "schema"),
        (
            json!({"schema": "2.0", "config": {"streaming_mode": true}, "body": {"elements": []}}),
            "config.streaming_mode",
        ),
        (body(json!([{"tag": "iframe", "content": "x"}])), "tag"),
        (
            body(json!([
                {"tag": "button", "name": "dup", "text": {"tag": "plain_text", "content": "A"}},
                {"tag": "button", "name": "dup", "text": {"tag": "plain_text", "content": "B"}}
            ])),
            "name.duplicate",
        ),
        (
            body(json!([{
                "tag": "form",
                "name": "f_x",
                "elements": [
                    {"tag": "input", "name": "field"},
                    {"tag": "button", "name": "wrong", "text": {"tag": "plain_text", "content": "Go"}, "value": {"actionId": "x"}, "form_action_type": "submit"}
                ]
            }])),
            "form.submit.name",
        ),
        (
            body(json!([{
                "tag": "form",
                "name": "f_x",
                "elements": [{
                    "tag": "form",
                    "name": "f_inner",
                    "elements": []
                }]
            }])),
            "form.nested",
        ),
        (
            body(json!(
                (0..201).map(|_| json!({"tag": "hr"})).collect::<Vec<_>>()
            )),
            "body.elements.max",
        ),
        (
            body(json!(
                (0..6)
                    .map(|_| json!({
                        "tag": "table",
                        "page_size": 1,
                        "columns": [{"name": "c0"}],
                        "rows": []
                    }))
                    .collect::<Vec<_>>()
            )),
            "table.count",
        ),
        (
            body(json!(
                (0..6)
                    .map(|_| json!({
                        "tag": "chart",
                        "chart_spec": {"type": "bar"}
                    }))
                    .collect::<Vec<_>>()
            )),
            "chart.count",
        ),
        (table(0, json!([])), "table.page_size"),
        (table(1, json!([{"c0": "a", "c1": "b"}])), "table.row"),
        (
            body(json!([{"tag": "chart", "chart_spec": {"type": "radar"}}])),
            "chart.type",
        ),
        (
            body(json!([{
                "tag": "chart",
                "element_id": "thisIdentifierIsWayTooLong",
                "chart_spec": {"type": "bar"}
            }])),
            "element_id.length",
        ),
        (
            body(json!([
                {"tag": "chart", "element_id": "same", "chart_spec": {"type": "bar"}},
                {"tag": "chart", "element_id": "same", "chart_spec": {"type": "pie"}}
            ])),
            "element_id.duplicate",
        ),
        (
            body(json!([{
                "tag": "chart",
                "element_id": "",
                "chart_spec": {"type": "bar"}
            }])),
            "element_id",
        ),
        (large_markdown, "size"),
    ];

    for (value, expected_rule) in cases {
        let first = validate_feishu(&FeishuCard::from_json(value.clone()))
            .expect_err("invalid card must fail validation");
        let second = validate_feishu(&FeishuCard::from_json(value))
            .expect_err("invalid card must fail validation deterministically");
        assert_eq!(first, second);
        assert!(
            first.iter().any(|issue| issue.rule() == expected_rule),
            "expected rule {expected_rule:?}, got: {first}"
        );
        assert_eq!(first.len(), first.issues().len());
        assert_eq!(first.len(), first.iter().count());
        assert!(!first.is_empty());
        assert!(
            first
                .to_string()
                .starts_with("Feishu card validation failed")
        );
        let error: &dyn std::error::Error = &first;
        assert!(error.to_string().contains(expected_rule));
        for issue in first.iter() {
            assert!(!issue.path().is_empty());
            assert!(!issue.rule().is_empty());
            assert!(!issue.message().is_empty());
            assert_eq!(
                issue.to_string(),
                format!("{}: [{}] {}", issue.path(), issue.rule(), issue.message())
            );
        }
    }
}

// --- issue #17: Malformed interactions are diagnostic no-ops --------------

/// Deviation tracked in
/// [issue #17](https://github.com/SXongin/crabui/issues/17) and
/// [ADR 0008](docs/adr/0008-feishu-channel-runtime-callbacks-host-boundary.md):
/// malformed host interactions leave the card, record, state, revision,
/// diagnostics, and forms unchanged and append a one-shot `runtime-error`
/// diagnostic; unknown parseable targets delegate to core's diagnostic no-op.
#[test]
fn deviation_malformed_host_interactions_are_one_shot_diagnostic_noops() {
    let source = r#"$count = 0
$title = ""
$name = ""
root = Root([label, input, actions, frm])
label = Section("Count: " + $count)
input = TextInput("Title", $title)
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
frm = Form("Task", "Save", [TextInput("Name", $name)])
"#;
    let (mut session, opened) = render_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let before_card = opened.card.clone();
    let before_forms = opened.forms.clone();

    let malformed = [
        Interaction {
            action_id: Some("root.children[2].items[0]".to_owned()),
            value: Some(string("v")),
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: None,
            value: None,
            patch: None,
        },
        Interaction {
            action_id: Some(String::new()),
            value: None,
            patch: None,
        },
        Interaction {
            action_id: Some("root.children[0]".to_owned()),
            value: None,
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: Some("root.children[1]".to_owned()),
            value: None,
            patch: None,
        },
        Interaction {
            action_id: Some("root.children[2].items[0]".to_owned()),
            value: Some(string("v")),
            patch: None,
        },
    ];

    for interaction in malformed {
        let result = session.apply_interaction(interaction);
        assert_eq!(result.card, before_card);
        assert_eq!(result.record, before_record);
        assert_eq!(result.record.state, before_record.state);
        assert!(result.effects.is_empty());
        assert!(result.events.is_empty());
        assert_eq!(result.forms, before_forms);
        assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
        assert!(has_runtime_error(&result), "{:?}", result.diagnostics);
        assert_eq!(session.snapshot(), &before_snapshot);
        assert_eq!(session.record(), before_record);
        assert_eq!(session.snapshot().revision(), before_snapshot.revision());
        assert!(session.snapshot().diagnostics().is_empty());
    }

    // Parseable unknown targets delegate to core's diagnostic no-op.
    let unknown = session.apply_interaction(Interaction {
        action_id: Some("missing.target".to_owned()),
        value: Some(string("v")),
        patch: None,
    });
    assert_eq!(unknown.card, before_card);
    assert_eq!(unknown.record, before_record);
    assert!(unknown.effects.is_empty());
    assert!(unknown.events.is_empty());
    assert_eq!(unknown.diagnostics.len(), 1, "{:?}", unknown.diagnostics);
    assert!(has_runtime_error(&unknown));
    assert_eq!(session.snapshot(), &before_snapshot);

    // Commands rejected by the channel likewise keep the session intact.
    let rejected_command = session.dispatch_command(Command::Refresh {
        query: "missing".to_owned(),
    });
    assert_eq!(rejected_command.card, before_card);
    assert_eq!(rejected_command.record, before_record);
    assert!(rejected_command.effects.is_empty());
    assert!(rejected_command.events.is_empty());
    assert!(has_runtime_error(&rejected_command));
    assert_eq!(session.snapshot(), &before_snapshot);

    // The diagnostic is one-shot: a valid interaction succeeds with a clean
    // result and does not inherit the earlier errors.
    let clean = session.apply_action("root.children[2].items[0]");
    assert!(clean.diagnostics.is_empty(), "{:?}", clean.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(clean.record, session.record());
}

#[test]
fn deviation_streaming_interactions_are_rejected_without_side_effects() {
    let channel = channel();
    let (mut session, _) = channel.open_streaming();
    let pushed = session.push_source(
        "$count = 0\nroot = Root([btn])\nbtn = Button(\"Go\", Action([@Set($count, 1)]))\n",
    );
    assert!(!pushed.card.as_json()["body"]["elements"].is_null());
    let result = session.apply_action("root.children[0]");
    assert_eq!(result.card, pushed.card);
    assert_eq!(result.record, pushed.record);
    assert!(result.effects.is_empty());
    assert!(result.events.is_empty());
    assert!(has_runtime_error(&result), "{:?}", result.diagnostics);
}
