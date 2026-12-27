//! Reference scenario parity for the first-party Feishu channel tests.
//!
//! Ported from the first-party `SXongin/openui` `feat/channels-feishu` branch
//! (`packages/channels/src/__tests__/{feishu,interaction,engine,golden,schema}.test.ts`,
//! commit `7c49a04d5`) under ADR 0002. Every applicable scenario runs through
//! the public `crabui-channel-feishu` API. Behavior that intentionally differs
//! under ADR 0008 asserts the deliberate behavior instead and links issue #17;
//! see also `tests/deviations.rs`.
//!
//! Coverage matrix:
//!
//! - `feishu.test.ts`: all 10 scenarios ported (debounce/timer helper replaced
//!   by synchronous streaming previews because debounce is host-owned per ADR
//!   0008).
//! - `interaction.test.ts`: button/input/form sugar, batched submit, patch-only,
//!   unknown action, and WhatsApp list-pick option semantics ported through the
//!   Feishu channel. Skipped as genuinely channel-specific:
//!   `WhatsApp typing indicator marks the message read` (WhatsApp transport
//!   payload), `WhatsApp Location skips missing or out-of-range coordinates`
//!   (no Feishu Location component), and `WhatsApp card photos and map pins
//!   render as native payloads` (WhatsApp native payload shape).
//! - `engine.test.ts`: all 5 scenarios ported (unparseable-source error copy is
//!   the ADR 0008 neutral fallback + diagnostics deviation).
//! - `golden.test.ts`: the 5 Feishu scenarios (`render:feishuCounter`,
//!   `render:feishuContent`, `feishu:action:inc`, `feishu:action:sel=low`,
//!   `feishu:submit:save`) ported against checked-in card goldens. Skipped:
//!   every Slack/Teams/Discord/Telegram/WhatsApp scenario and modal/action
//!   fixture (other channel engines and payload shapes not implemented by this
//!   crate).
//! - `schema.test.ts`: the 5 Feishu scenarios validated with `validate_feishu`.
//!   Skipped: Slack/Teams/Discord/Telegram/WhatsApp schema validators (other
//!   channel payload formats).

#[allow(dead_code)]
mod common;

use common::read_golden;
use crabui_channel_feishu::{
    CallbackError, FeishuChannel, FeishuConfig, FormSpec, Interaction, MessageRecord, Number,
    Object, PromptOptions, RenderResult, Value, decode_card_action, feishu_system_prompt,
    validate_feishu,
};
use serde_json::{Value as JsonValue, json};

// The reference `content` program reused `$team` for both its standalone
// Select and its Form Select. Under ADR 0008 that duplicate generated `name`
// returns the neutral collision fallback (asserted below), so the general
// rendering scenarios use a non-colliding standalone `$priority` select while
// keeping the rest of the reference program intact.
const REFERENCE_CONTENT: &str = r#"$count = 0
$priority = "core"
$title = ""
$points = 3
$team = "core"
$saved = "no"
h = Header("Sprint status")
s = Section("Count: " + $count)
f = Fields([Field("Open", "8"), Field("Done", "5")])
t = Table(["Task", "State"], [["Login fix", "Done"]])
c = Chart("bar", ["Todo", "Done"], [5, 8], "Issues")
sel = Select("priority", $priority, [Option("core", "Core"), Option("web", "Web")])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes")]))
inc = Button("+1", Action([@Set($count, $count + 1)]))
row = Actions([inc, LinkButton("Docs", "https://example.com")])
root = Root([h, s, f, t, c, sel, row, frm])
"#;

const REFERENCE_CONTENT_COLLISION: &str = r#"$count = 0
$title = ""
$points = 3
$team = "core"
$saved = "no"
h = Header("Sprint status")
s = Section("Count: " + $count)
f = Fields([Field("Open", "8"), Field("Done", "5")])
t = Table(["Task", "State"], [["Login fix", "Done"]])
c = Chart("bar", ["Todo", "Done"], [5, 8], "Issues")
sel = Select("team", $team, [Option("core", "Core"), Option("web", "Web")])
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes")]))
inc = Button("+1", Action([@Set($count, $count + 1)]))
row = Actions([inc, LinkButton("Docs", "https://example.com")])
root = Root([h, s, f, t, c, sel, row, frm])
"#;

const FEISHU_COUNTER: &str = r#"$count = 0
title = Header("Counter")
label = Section("Count is **" + $count + "**")
inc = Button("+1", Action([@Set($count, $count + 1)]))
dec = Button("-1", Action([@Set($count, $count - 1)]))
reset = Button("Reset", Action([@Reset($count)]))
row = Actions([inc, dec, reset])
root = Root([title, label, row])
"#;

const FEISHU_CONTENT: &str = r#"$issues = 8
$priority = "high"
$title = ""
$desc = ""
$points = 3
$team = "core"
$saved = "no"
h = Header("Sprint status")
s = Section("Open issues: **" + $issues + "**")
f = Fields([Field("Open", "" + $issues), Field("Done", "5"), Field("Status", "On track")])
d = Divider()
t = Table(["Task", "Owner", "State"], [["Login fix", "Ada", "Done"], ["Card API", "Linus", "In progress"], ["Docs", "Grace", "Todo"]])
c = Chart("bar", ["Todo", "Doing", "Done"], [5, 3, 8], "Issues by state")
q = Quote("Ship early, ship often")
cd = Code("npm start", "bash")
l = List(["first", "second"], true)
img = Image("https://example.com/x.png", "team")
md = Markdown("Some **bold** and [a link](https://example.com)")
ctx = Context("Updated just now")
sel = Select("priority", $priority, [Option("high", "High"), Option("low", "Low"), Option("all", "All")])
frm = Form("New task", "Create", [TextInput("Title", $title), TextArea("Description", $desc), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes"), @Set($issues, $issues + 1)]))
link = LinkButton("Docs", "https://example.com/docs")
row = Actions([link])
status = Section("Priority: " + $priority + " · Open: " + $issues + " · Saved: " + $saved)
root = Root([h, s, f, d, t, c, q, cd, l, img, md, ctx, sel, row, frm, status])
"#;

fn channel() -> FeishuChannel {
    FeishuChannel::new(FeishuConfig::default()).expect("channel constructs")
}

fn render(source: &str) -> RenderResult {
    let (_, result) = channel().open_ready(&MessageRecord::new(source));
    result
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

fn assert_valid(result: &RenderResult) {
    validate_feishu(&result.card).unwrap_or_else(|errors| {
        panic!(
            "rendered card failed validation: {errors}\n{:?}",
            result.card.as_json()
        )
    });
}

fn assert_card_golden(result: &RenderResult, name: &str) {
    let expected: JsonValue =
        serde_json::from_str(&read_golden(name)).expect("golden is valid JSON");
    assert_eq!(result.card.as_json(), &expected, "card differs from {name}");
    assert_valid(result);
}

fn find_button_action_id(value: &JsonValue, label: &str) -> Option<String> {
    match value {
        JsonValue::Object(map) => {
            if map.get("tag").and_then(JsonValue::as_str) == Some("button")
                && map
                    .get("text")
                    .and_then(|text| text.get("content"))
                    .and_then(JsonValue::as_str)
                    == Some(label)
            {
                let behavior_action = map
                    .get("behaviors")
                    .and_then(JsonValue::as_array)
                    .and_then(|behaviors| behaviors.first())
                    .and_then(|behavior| behavior.get("value"))
                    .and_then(|value| value.get("actionId"))
                    .and_then(JsonValue::as_str);
                let direct_action = map
                    .get("value")
                    .and_then(|value| value.get("actionId"))
                    .and_then(JsonValue::as_str);
                return behavior_action.or(direct_action).map(str::to_owned);
            }
            map.values()
                .find_map(|child| find_button_action_id(child, label))
        }
        JsonValue::Array(items) => items
            .iter()
            .find_map(|child| find_button_action_id(child, label)),
        _ => None,
    }
}

fn find_tag_action_id(value: &JsonValue, tag: &str) -> Option<String> {
    match value {
        JsonValue::Object(map) => {
            if map.get("tag").and_then(JsonValue::as_str) == Some(tag) {
                return map
                    .get("behaviors")
                    .and_then(JsonValue::as_array)
                    .and_then(|behaviors| behaviors.first())
                    .and_then(|behavior| behavior.get("value"))
                    .and_then(|value| value.get("actionId"))
                    .and_then(JsonValue::as_str)
                    .map(str::to_owned);
            }
            map.values()
                .find_map(|child| find_tag_action_id(child, tag))
        }
        JsonValue::Array(items) => items
            .iter()
            .find_map(|child| find_tag_action_id(child, tag)),
        _ => None,
    }
}

fn find_element_by_tag<'a>(value: &'a JsonValue, tag: &str) -> Option<&'a JsonValue> {
    match value {
        JsonValue::Object(map) => {
            if map.get("tag").and_then(JsonValue::as_str) == Some(tag) {
                return Some(value);
            }
            map.values()
                .find_map(|child| find_element_by_tag(child, tag))
        }
        JsonValue::Array(items) => items
            .iter()
            .find_map(|child| find_element_by_tag(child, tag)),
        _ => None,
    }
}

fn form_path(result: &RenderResult) -> String {
    result.forms[0].instance_path().as_str().to_owned()
}

fn decode(payload: &JsonValue, forms: &[FormSpec]) -> Result<Interaction, CallbackError> {
    decode_card_action(payload, forms)
}

// --- feishu.test.ts -------------------------------------------------------

#[test]
fn reference_feishu_reused_variable_triggers_adr0008_collision_fallback() {
    // Extended reference behavior: the original content program reuses $team
    // in both the standalone Select and the Form Select. ADR 0008 deviation
    // (issue #17) returns the neutral fallback card plus a one-shot
    // render-error diagnostic instead of duplicate Feishu names.
    let result = render(REFERENCE_CONTENT_COLLISION);
    assert_eq!(result.card.fallback_text(), "…");
    assert_eq!(
        result.card.as_json()["body"]["elements"],
        json!([{"tag": "markdown", "content": "…"}])
    );
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "render-error"),
        "{:?}",
        result.diagnostics
    );
    assert_valid(&result);
}

#[test]
fn reference_feishu_renders_one_card_document_with_native_header() {
    let result = render(REFERENCE_CONTENT);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let card = result.card.as_json();
    assert_eq!(card["schema"], "2.0");
    assert_eq!(card["config"]["update_multi"], true);
    assert_eq!(card["header"]["title"]["content"], "Sprint status");
    assert_eq!(card["header"]["template"], "blue");
    let elements = card["body"]["elements"].as_array().expect("elements");
    for required in ["table", "chart", "form", "column_set", "markdown"] {
        assert!(
            elements
                .iter()
                .any(|element| element.get("tag").and_then(JsonValue::as_str) == Some(required)),
            "expected a native {required} element: {elements:?}"
        );
    }
    let chart = find_element_by_tag(card, "chart").expect("chart element");
    assert_eq!(chart["chart_spec"]["type"], "bar");
    assert_eq!(result.forms.len(), 1);
    assert_valid(&result);
}

#[test]
fn reference_feishu_button_callback_decodes_and_updates_the_card() {
    let (mut session, opened) = render_session(REFERENCE_CONTENT);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    // Reference decode shape: the TS action id is the statement name.
    let decoded = decode(
        &json!({"event": {"action": {"value": {"actionId": "inc"}}}}),
        &opened.forms,
    )
    .expect("button callback decodes");
    assert_eq!(decoded.action_id.as_deref(), Some("inc"));
    assert_eq!(decoded.value, None);
    assert_eq!(decoded.patch, None);

    let action_id = find_button_action_id(opened.card.as_json(), "+1")
        .expect("rendered +1 button carries an actionId");
    let applied = session.apply_interaction(Interaction {
        action_id: Some(action_id),
        value: None,
        patch: None,
    });
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        applied.card.as_json()["body"]["elements"][0]["content"],
        "Count: 1"
    );
    assert_valid(&applied);
}

#[test]
fn reference_feishu_standalone_select_callback_carries_its_option() {
    let decoded = decode(
        &json!({
            "event": {
                "action": {
                    "value": {"actionId": "sel"},
                    "option": "web"
                }
            }
        }),
        &[],
    )
    .expect("select callback decodes");
    assert_eq!(decoded.action_id.as_deref(), Some("sel"));
    assert_eq!(decoded.value, Some(string("web")));
    assert_eq!(decoded.patch, None);

    let (mut session, opened) = render_session(REFERENCE_CONTENT);
    let action_id = find_tag_action_id(opened.card.as_json(), "select_static")
        .expect("select element carries an actionId");
    let live = decode(
        &json!({"action": {"value": {"actionId": action_id}, "option": "web"}}),
        &opened.forms,
    )
    .expect("live select callback decodes");
    let applied = session.apply_interaction(live);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$priority"),
        Some(&string("web"))
    );
    let select =
        find_element_by_tag(applied.card.as_json(), "select_static").expect("select element");
    assert_eq!(select["initial_option"], "Web");
}

#[test]
fn reference_feishu_form_submit_works_when_feishu_omits_button_value() {
    // ADR 0008 deviation (issue #17): patch keys are field names without `$`,
    // matching core `SubmitForm`, instead of the TS `$variable` keys.
    let result = render(REFERENCE_CONTENT);
    let form_id = form_path(&result);
    let decoded = decode(
        &json!({
            "event": {
                "action": {
                    "name": form_id,
                    "form_value": {"title": "Login bug", "points": "5", "team": "web"}
                }
            }
        }),
        &result.forms,
    )
    .expect("no-value form submit decodes");
    assert_eq!(decoded.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(decoded.value, None);
    assert_eq!(
        decoded.patch,
        Some(patch(vec![
            ("title", string("Login bug")),
            ("points", number(5.0)),
            ("team", string("web")),
        ]))
    );
}

#[test]
fn reference_feishu_form_submit_coerces_numbers_and_runs_form_action() {
    // ADR 0008 deviation (issue #17): field-name patch keys filter/coerce
    // against the matching FormSpec, then core runs the form descriptor action.
    let result = render(REFERENCE_CONTENT);
    let form_id = form_path(&result);
    let decoded = decode(
        &json!({
            "event": {
                "action": {
                    "value": {"actionId": form_id},
                    "name": "submit",
                    "form_value": {"title": "Login bug", "points": "5", "team": "web"}
                }
            }
        }),
        &result.forms,
    )
    .expect("form submit decodes");
    assert_eq!(
        decoded.patch,
        Some(patch(vec![
            ("title", string("Login bug")),
            ("points", number(5.0)),
            ("team", string("web")),
        ]))
    );

    let (mut session, _) = render_session(REFERENCE_CONTENT);
    let applied = session.apply_interaction(decoded);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(5.0))
    );
}

#[test]
fn reference_feishu_long_form_and_field_names_survive_no_value_fallback() {
    // ADR 0008 deviation (issue #17): form ids and names are stable
    // InstancePaths (`f_<path>`, `<path>`) rather than statement names; field
    // names remain the bound `$variable` without `$`.
    let long_var = "veryLongVariableNameForPoints";
    let long_form = "formWithAVeryLongStatementName";
    let source = format!(
        r#"${long_var} = 3
{long_form} = Form("Long", "Save", [NumberInput("Points", ${long_var})])
root = Root([{long_form}])
"#
    );
    let result = render(&source);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let form_id = form_path(&result);
    let form = find_element_by_tag(result.card.as_json(), "form").expect("form element");
    assert_eq!(form["name"], format!("f_{form_id}"));
    let input = find_element_by_tag(result.card.as_json(), "input").expect("input element");
    assert_eq!(input["name"], long_var);
    let submit = find_button_action_id(result.card.as_json(), "Save").expect("submit button");
    assert_eq!(submit, form_id);
    let submit_element = find_element_by_tag(result.card.as_json(), "button").expect("button");
    assert_eq!(submit_element["name"], form_id);

    let mut form_value = serde_json::Map::new();
    form_value.insert(long_var.to_owned(), json!("5"));
    let payload = json!({
        "event": {
            "action": {
                "name": form_id,
                "form_value": form_value
            }
        }
    });
    let decoded = decode(&payload, &result.forms).expect("long-name form submit decodes");
    assert_eq!(decoded.action_id.as_deref(), Some(form_id.as_str()));
    assert_eq!(decoded.patch, Some(patch(vec![(long_var, number(5.0))])));

    let (mut session, _) = render_session(&source);
    let applied = session.apply_interaction(decoded);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get(&format!("${long_var}")),
        Some(&number(5.0))
    );
}

#[test]
fn reference_feishu_standalone_number_input_coerces_its_callback_value() {
    let source = r#"$points = 3
n = NumberInput("Points", $points)
root = Root([n])
"#;
    let (mut session, opened) = render_session(source);
    let input = find_element_by_tag(opened.card.as_json(), "input").expect("input element");
    let action_id = input["behaviors"][0]["value"]["actionId"]
        .as_str()
        .expect("input actionId")
        .to_owned();
    let decoded = decode(
        &json!({
            "event": {
                "action": {
                    "value": {"actionId": action_id, "kind": "number"},
                    "tag": "input",
                    "input_value": "5"
                }
            }
        }),
        &opened.forms,
    )
    .expect("numeric input decodes");
    assert_eq!(decoded.action_id.as_deref(), Some(action_id.as_str()));
    assert_eq!(decoded.value, Some(number(5.0)));
    let applied = session.apply_interaction(decoded);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(5.0))
    );
}

#[test]
fn reference_feishu_captured_live_callbacks_decode_to_channel_interactions() {
    let read = |name: &str| -> JsonValue {
        serde_json::from_str(&read_golden(name)).expect("callback fixture is valid JSON")
    };

    let button = decode(&read("callback-button.json"), &[]).expect("button fixture decodes");
    assert_eq!(button.action_id.as_deref(), Some("inc"));

    let select = decode(&read("callback-select.json"), &[]).expect("select fixture decodes");
    assert_eq!(select.action_id.as_deref(), Some("sel"));
    assert_eq!(select.value, Some(string("low")));

    let input = decode(&read("callback-input.json"), &[]).expect("input fixture decodes");
    assert_eq!(input.action_id.as_deref(), Some("note"));
    assert_eq!(input.value, Some(string("hello")));

    // ADR 0008 deviation (issue #17): without a matching FormSpec, field-name
    // keys pass through without numeric coercion (no synthetic `$` keys).
    let unmatched =
        decode(&read("callback-form-submit.json"), &[]).expect("unmatched form fixture decodes");
    assert_eq!(
        unmatched.patch,
        Some(patch(vec![
            ("title", string("bubu")),
            ("points", string("3")),
            ("team", string("web")),
        ]))
    );

    let matched = decode(
        &read("callback-form-submit-channel.json"),
        &result_forms_for_form(),
    )
    .expect("matched form fixture decodes");
    assert_eq!(
        matched.patch,
        Some(patch(vec![
            ("title", string("bubu")),
            ("points", number(1234.5)),
            ("team", string("web")),
        ]))
    );
}

fn result_forms_for_form() -> Vec<FormSpec> {
    // The checked-in channel fixture uses `root.children[0]` as its form path.
    let source = r#"$title = ""
$desc = ""
$points = 3
$team = "core"
$due = ""
root = Root([frm])
frm = Form("New task", "Create", [TextInput("Title", $title), TextArea("Description", $desc), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due)])
"#;
    let result = render(source);
    assert_eq!(result.forms.len(), 1);
    assert_eq!(form_path(&result), "root.children[0]");
    result.forms
}

#[test]
fn reference_feishu_validator_catches_duplicate_names_and_nested_forms() {
    let result = render(REFERENCE_CONTENT);

    let mut duplicate = result.card.as_json().clone();
    let elements = duplicate["body"]["elements"]
        .as_array_mut()
        .expect("elements");
    let form = elements
        .iter_mut()
        .find(|element| element["tag"] == "form")
        .expect("form element");
    let submit_name = form["elements"]
        .as_array()
        .expect("form children")
        .iter()
        .find(|element| element["tag"] == "button")
        .and_then(|button| button["name"].as_str())
        .expect("submit button name")
        .to_owned();
    form["name"] = json!(submit_name);
    let card = crabui_channel_feishu::FeishuCard::from_json(duplicate);
    let errors = validate_feishu(&card).expect_err("duplicate form/button name fails");
    assert!(
        errors.iter().any(|issue| issue
            .message()
            .contains(&format!("duplicate name \"{submit_name}\""))),
        "{errors}"
    );

    let mut nested = result.card.as_json().clone();
    let elements = nested["body"]["elements"].as_array_mut().expect("elements");
    let index = elements
        .iter()
        .position(|element| element["tag"] == "form")
        .expect("form index");
    let inner = elements[index].clone();
    elements[index]["elements"]
        .as_array_mut()
        .expect("form children")
        .push(inner);
    let nested = crabui_channel_feishu::FeishuCard::from_json(nested);
    let errors = validate_feishu(&nested).expect_err("nested form fails");
    assert!(
        errors
            .iter()
            .any(|issue| issue.message().contains("form cannot be nested")),
        "{errors}"
    );
}

#[test]
fn reference_feishu_streamed_previews_render_without_timers_or_last_newline_cut() {
    // Reference `createCardPreview` debounces and cuts at the last newline with
    // a timer/async helper. ADR 0008 deviation (issue #17): the host owns
    // debounce and every push renders the implicit-closing Streaming snapshot.
    let channel = channel();
    let (mut session, initial) = channel.open_streaming();
    assert_eq!(initial.card.as_json()["schema"], "2.0");
    assert_valid(&initial);

    for chunk in [
        "h = Header(\"Downloads\")\n",
        "f = Fields([Field(\"Open\", \"1\")])\n",
    ] {
        let partial = session.push_source(chunk);
        assert_valid(&partial);
        assert!(partial.effects.is_empty());
        assert!(partial.events.is_empty());
        assert_eq!(partial.card.fallback_text(), "…");
    }

    let complete = session.push_source("root = Root([h, f])\n");
    assert_valid(&complete);
    assert!(complete.effects.is_empty());
    assert!(complete.events.is_empty());
    assert!(
        complete.card.as_json().to_string().contains("Downloads"),
        "final preview must show the header: {:?}",
        complete.card.as_json()
    );
    let finished = session.finish_source();
    assert_valid(&finished);

    // No last-newline cut: an unterminated partial tail still renders.
    let (mut tail, _) = channel.open_streaming();
    let partial = tail.push_source("root = Root([s])\ns = Section(\"hel");
    assert_valid(&partial);
    assert!(partial.effects.is_empty());
    assert!(partial.events.is_empty());
    assert_eq!(
        partial.card.as_json()["body"]["elements"][0]["content"],
        "hel"
    );
}

// --- interaction.test.ts --------------------------------------------------

#[test]
fn reference_interaction_apply_action_is_sugar_for_button() {
    let opened = render(FEISHU_COUNTER);
    let action_id = find_button_action_id(opened.card.as_json(), "+1").expect("+1 actionId");

    let (mut direct, _) = render_session(FEISHU_COUNTER);
    let (mut sugar, _) = render_session(FEISHU_COUNTER);
    let from_interaction = direct.apply_interaction(Interaction {
        action_id: Some(action_id.clone()),
        value: None,
        patch: None,
    });
    let from_action = sugar.apply_action(&action_id);
    assert_eq!(from_action, from_interaction);
    assert_eq!(sugar.snapshot(), direct.snapshot());
    assert_eq!(sugar.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        from_action.card.as_json()["body"]["elements"][0]["content"],
        "Count is **1**"
    );
}

#[test]
fn reference_interaction_bound_input_select_updates_priority_variable() {
    // Reference `applyAction(controls, "sel", "low")` passes a value through
    // `applyAction`; ADR 0006/0008 shape keeps `apply_action(&str)` action-id
    // only, so the bound input path is exercised through `apply_interaction`
    // and the decoded select callback.
    let source = r#"$priority = "high"
sel = Select("priority", $priority, [Option("low", "Low"), Option("high", "High")])
root = Root([sel])
"#;
    let (mut session, opened) = render_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    let action_id =
        find_tag_action_id(opened.card.as_json(), "select_static").expect("select actionId");

    let (mut direct, _) = render_session(source);
    let from_interaction = direct.apply_interaction(Interaction {
        action_id: Some(action_id.clone()),
        value: Some(string("low")),
        patch: None,
    });
    let decoded = decode(
        &json!({"action": {"value": {"actionId": action_id}, "option": "low"}}),
        &opened.forms,
    )
    .expect("select callback decodes");
    let from_callback = session.apply_interaction(decoded);
    assert_eq!(from_callback, from_interaction);
    assert_eq!(session.snapshot(), direct.snapshot());
    assert_eq!(
        session.snapshot().state().get("$priority"),
        Some(&string("low"))
    );
}

#[test]
fn reference_interaction_submit_form_is_sugar_for_apply_interaction() {
    // ADR 0008 deviation (issue #17): patches are keyed by field names, not
    // `$variable` names.
    let source = r#"$title = ""
$points = 3
$saved = "no"
frm = Form("Task", "Save", [TextInput("Title", $title), NumberInput("Points", $points)], Action([@Set($saved, "yes")]))
status = Section("Saved: " + $saved)
root = Root([frm, status])
"#;
    let opened = render(source);
    let form_id = form_path(&opened);
    let form_patch = patch(vec![("title", string("Hi")), ("points", number(7.0))]);

    let (mut direct, _) = render_session(source);
    let (mut sugar, _) = render_session(source);
    let from_primitive = direct.apply_interaction(Interaction {
        action_id: Some(form_id.clone()),
        value: None,
        patch: Some(form_patch.clone()),
    });
    let from_sugar = sugar.submit_form(&form_id, form_patch);
    assert_eq!(from_sugar, from_primitive);
    assert_eq!(sugar.snapshot(), direct.snapshot());
    assert_eq!(sugar.snapshot().state().get("$saved"), Some(&string("yes")));
    assert_eq!(sugar.snapshot().state().get("$points"), Some(&number(7.0)));
}

#[test]
fn reference_interaction_batched_submit_merges_patch_before_plan_runs() {
    let source = r#"$count = 0
$saved = "no"
root = Root([frm, actions, status])
frm = Form("Counter", "Save", [NumberInput("Count", $count)], Action([@Set($count, $count + 1)]))
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
status = Section("Count: " + $count)
"#;
    let opened = render(source);
    let form_id = form_path(&opened);
    let (mut session, _) = render_session(source);
    let submitted = session.submit_form(&form_id, patch(vec![("count", number(10.0))]));
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$count"),
        Some(&number(11.0)),
        "patch merges before the form action plan runs"
    );

    // ADR 0008 deviation (issue #17): a button action id plus a patch is not
    // a batched button submit; patch routes to SubmitForm and must resolve to
    // a served form instance, so a button target is a one-shot malformed no-op.
    let button_id = find_button_action_id(opened.card.as_json(), "+1").expect("button actionId");
    let (mut other, opened) = render_session(source);
    let before_record = other.record();
    let rejected = other.apply_interaction(Interaction {
        action_id: Some(button_id),
        value: None,
        patch: Some(patch(vec![("count", number(10.0))])),
    });
    assert_eq!(rejected.card, opened.card);
    assert_eq!(
        rejected.record, before_record,
        "malformed batched submit must not change the record"
    );
    assert!(
        rejected
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "runtime-error")
    );
}

#[test]
fn reference_interaction_patch_only_is_rejected_as_malformed() {
    // Reference patch-only interaction merges straight into `$state`; ADR 0008
    // deviation (issue #17): patch routes to `SubmitForm`, so a missing action
    // id is a malformed one-shot diagnostic no-op. Patch application still
    // works through a form instance.
    let source = r#"$count = 0
root = Root([frm, status])
frm = Form("Counter", "Save", [NumberInput("Count", $count)])
status = Section("Count: " + $count)
"#;
    let opened = render(source);
    let (mut session, _) = render_session(source);
    let before_record = session.record();
    let patch_only = session.apply_interaction(Interaction {
        action_id: None,
        value: None,
        patch: Some(patch(vec![("count", number(5.0))])),
    });
    assert_eq!(patch_only.card, opened.card);
    assert_eq!(patch_only.record, before_record);
    assert!(
        patch_only
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "runtime-error")
    );
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(0.0)));

    let form_id = form_path(&opened);
    let submitted = session.submit_form(&form_id, patch(vec![("count", number(5.0))]));
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(5.0)));
    assert_eq!(
        submitted.card.as_json()["body"]["elements"][1]["content"],
        "Count: 5"
    );
}

#[test]
fn reference_interaction_unknown_action_id_is_noop_rerender() {
    // ADR 0008 deviation (issue #17): unknown parseable targets delegate to
    // core's diagnostic no-op, leaving the card/state unchanged while adding a
    // one-shot runtime-error diagnostic.
    let opened = render(FEISHU_COUNTER);
    let (mut session, _) = render_session(FEISHU_COUNTER);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let result = session.apply_action("nope");
    assert_eq!(result.card, opened.card);
    assert_eq!(result.record, before_record);
    assert_eq!(session.snapshot().state(), before_snapshot.state());
    assert_eq!(session.snapshot(), &before_snapshot);
    assert!(result.effects.is_empty());
    assert!(result.events.is_empty());
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    assert_eq!(result.diagnostics[0].code(), "runtime-error");
}

#[test]
fn reference_interaction_whatsapp_list_pick_option_sets_bound_variable() {
    // The WhatsApp list-payload decoder is transport-specific and skipped; the
    // underlying option-value interaction is ported through a Feishu Select.
    let source = r#"$place = ""
sel = Select("place", $place, [Option("vt", "Vela Trattoria"), Option("nr", "Nonna Rosa")])
status = Section("Place: " + $place)
root = Root([sel, status])
"#;
    let (mut session, opened) = render_session(source);
    let action_id =
        find_tag_action_id(opened.card.as_json(), "select_static").expect("select actionId");
    let decoded = decode(
        &json!({"action": {"value": {"actionId": action_id}, "option": "vt"}}),
        &opened.forms,
    )
    .expect("select option decodes");
    let applied = session.apply_interaction(decoded);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(
        session.snapshot().state().get("$place"),
        Some(&string("vt"))
    );
    assert_eq!(
        applied.card.as_json()["body"]["elements"][1]["content"],
        "Place: vt"
    );
}

// --- engine.test.ts -------------------------------------------------------

#[test]
fn reference_engine_counter_render_action_reset_round_trips_state() {
    let (mut session, r0) = render_session(FEISHU_COUNTER);
    assert!(r0.diagnostics.is_empty(), "{:?}", r0.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(0.0)));
    assert_eq!(
        r0.card.as_json()["body"]["elements"][0]["content"],
        "Count is **0**"
    );
    for label in ["+1", "-1", "Reset"] {
        assert!(
            find_button_action_id(r0.card.as_json(), label).is_some(),
            "expected button {label}"
        );
    }

    let inc = find_button_action_id(r0.card.as_json(), "+1").expect("inc");
    let r1 = session.apply_action(&inc);
    assert!(r1.diagnostics.is_empty(), "{:?}", r1.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        r1.card.as_json()["body"]["elements"][0]["content"],
        "Count is **1**"
    );

    let reset = find_button_action_id(r1.card.as_json(), "Reset").expect("reset");
    let r2 = session.apply_action(&reset);
    assert!(r2.diagnostics.is_empty(), "{:?}", r2.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(0.0)));
    assert_eq!(
        r2.card.as_json()["body"]["elements"][0]["content"],
        "Count is **0**"
    );
}

#[test]
fn reference_engine_unparseable_source_uses_neutral_fallback_and_diagnostics() {
    // ADR 0008 deviation (issue #17): no hardcoded English "Could not render UI"
    // error card; failures stay in diagnostics and the card is the neutral
    // fallback.
    let result = render("this is not openui-lang");
    assert!(
        !result.diagnostics.is_empty(),
        "parse failure must be diagnosed"
    );
    assert_eq!(result.card.fallback_text(), "…");
    assert_eq!(
        result.card.as_json()["body"]["elements"],
        json!([{"tag": "markdown", "content": "…"}])
    );
    assert!(
        !result
            .card
            .as_json()
            .to_string()
            .contains("Could not render"),
        "channel must not ship hardcoded error copy"
    );
    assert!(result.effects.is_empty());
    assert!(result.events.is_empty());
    assert!(result.forms.is_empty());
    assert_valid(&result);
}

#[test]
fn reference_engine_option_based_control_without_options_is_skipped() {
    let source = r#"$x = ""
empty = Select("empty", $x, [])
good = Button("Fine", Action([@Set($x, "1")]))
row = Actions([empty, good])
root = Root([row])
"#;
    let (mut session, opened) = render_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert_eq!(
        find_element_by_tag(opened.card.as_json(), "select_static"),
        None,
        "option-less select must not be rendered"
    );
    let columns = opened.card.as_json()["body"]["elements"][0]["columns"]
        .as_array()
        .expect("action columns");
    assert_eq!(columns.len(), 1, "only the good button survives");
    let action_id = find_button_action_id(opened.card.as_json(), "Fine").expect("good button");
    let applied = session.apply_action(&action_id);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(session.snapshot().state().get("$x"), Some(&string("1")));
}

#[test]
fn reference_engine_fallback_text_comes_from_first_header_or_section() {
    let with_header = render(FEISHU_COUNTER);
    assert_eq!(with_header.card.fallback_text(), "Counter");

    let from_section = render("root = Root([Section(\"Count is **3**\")])");
    assert_eq!(from_section.card.fallback_text(), "Count is 3");

    let empty = render("root = Root([])");
    assert_eq!(empty.card.fallback_text(), "…");
}

#[test]
fn reference_engine_system_prompt_teaches_interactive_vocabulary() {
    let default_prompt = feishu_system_prompt(&PromptOptions::default());
    for needle in ["Action(", "$", "Root(", "Chart(", "Form("] {
        assert!(
            default_prompt.contains(needle),
            "default prompt should mention {needle:?}"
        );
    }
    let interactive = feishu_system_prompt(&PromptOptions::default().bindings(true));
    for needle in ["Action(", "@Set", "@Reset", "$", "Root(", "Chart(", "Form("] {
        assert!(
            interactive.contains(needle),
            "interactive prompt should mention {needle:?}"
        );
    }
}

// --- golden.test.ts and schema.test.ts ------------------------------------

#[test]
fn reference_golden_feishu_counter_matches_checked_in_golden() {
    let result = render(FEISHU_COUNTER);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_card_golden(&result, "reference-feishu-counter.json");
    assert_eq!(result.card.fallback_text(), "Counter");
    assert!(result.forms.is_empty());
}

#[test]
fn reference_golden_feishu_content_matches_checked_in_golden() {
    let result = render(FEISHU_CONTENT);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_card_golden(&result, "card-content.json");
    assert_eq!(result.card.fallback_text(), "Sprint status");
    assert_eq!(result.forms.len(), 1);
    assert_eq!(
        result.forms[0].field_names().collect::<Vec<_>>(),
        ["title", "desc", "points", "team"]
    );
}

#[test]
fn reference_golden_feishu_action_inc_matches_checked_in_golden() {
    let (mut session, opened) = render_session(FEISHU_COUNTER);
    let action_id = find_button_action_id(opened.card.as_json(), "+1").expect("inc actionId");
    let applied = session.apply_action(&action_id);
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_card_golden(&applied, "reference-feishu-action-inc.json");
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(applied.card.fallback_text(), "Counter");
}

#[test]
fn reference_golden_feishu_action_select_low_matches_checked_in_golden() {
    let (mut session, opened) = render_session(FEISHU_CONTENT);
    let action_id =
        find_tag_action_id(opened.card.as_json(), "select_static").expect("select actionId");
    let applied = session.apply_interaction(Interaction {
        action_id: Some(action_id),
        value: Some(string("low")),
        patch: None,
    });
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_card_golden(&applied, "reference-feishu-action-sel-low.json");
    assert_eq!(
        session.snapshot().state().get("$priority"),
        Some(&string("low"))
    );
    assert_eq!(applied.card.fallback_text(), "Sprint status");
}

#[test]
fn reference_golden_feishu_submit_save_matches_checked_in_golden() {
    let opened = render(FEISHU_CONTENT);
    let form_id = form_path(&opened);
    let (mut session, _) = render_session(FEISHU_CONTENT);
    let applied = session.submit_form(
        &form_id,
        patch(vec![
            ("title", string("Login bug")),
            ("desc", string("Details")),
            ("points", number(5.0)),
            ("team", string("web")),
        ]),
    );
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_card_golden(&applied, "reference-feishu-submit-save.json");
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(
        session.snapshot().state().get("$issues"),
        Some(&number(9.0))
    );
    assert_eq!(applied.card.fallback_text(), "Sprint status");
}

#[test]
fn reference_feishu_malformed_callbacks_use_strict_callback_error() {
    // Extended for ADR 0008 (issue #17): the TS decoder returned an empty
    // interaction for malformed payloads; Rust returns deterministic errors.
    let cases = [
        json!([]),
        json!({}),
        json!({"action": {"value": {"actionId": 7}}}),
        json!({"action": {"value": ""}}),
        json!({"action": {"form_value": []}}),
        json!({"action": {"value": {"actionId": "inc"}, "option": "low", "input_value": "x"}}),
    ];
    for payload in cases {
        let first = decode(&payload, &[]).expect_err("malformed callback must fail");
        let second = decode(&payload, &[]).expect_err("malformed callback must fail");
        assert_eq!(first, second);
        assert!(!first.code().is_empty());
        assert!(!first.message().is_empty());
    }
}

#[test]
fn reference_feishu_full_structural_validation_covers_adr_0008_rules() {
    // Extended for ADR 0008 (issue #17): the reference prototype validator
    // did not reject streaming_mode, unknown tags, or overlong element ids.
    let opened = render(FEISHU_COUNTER);

    let mut streaming = opened.card.as_json().clone();
    streaming["config"]["streaming_mode"] = json!(true);
    let errors = validate_feishu(&crabui_channel_feishu::FeishuCard::from_json(streaming))
        .expect_err("streaming_mode true must be rejected");
    assert!(
        errors
            .iter()
            .any(|issue| issue.rule() == "config.streaming_mode")
    );

    let mut unknown_tag = opened.card.as_json().clone();
    unknown_tag["body"]["elements"][0]["tag"] = json!("iframe");
    let errors = validate_feishu(&crabui_channel_feishu::FeishuCard::from_json(unknown_tag))
        .expect_err("unknown tag must be rejected");
    assert!(errors.iter().any(|issue| issue.rule() == "tag"));

    let mut long_id = opened.card.as_json().clone();
    long_id["body"]["elements"][0] = json!({
        "tag": "chart",
        "element_id": "thisElementIdIsOverTwentyChars",
        "chart_spec": {"type": "bar"}
    });
    let errors = validate_feishu(&crabui_channel_feishu::FeishuCard::from_json(long_id))
        .expect_err("overlong element_id must be rejected");
    assert!(
        errors
            .iter()
            .any(|issue| issue.rule() == "element_id.length")
    );
}

#[test]
fn reference_schema_validation_passes_for_all_feishu_scenarios() {
    let mut results = Vec::new();
    let counter = render(FEISHU_COUNTER);
    results.push(("render:feishuCounter", counter.clone()));
    results.push(("render:feishuContent", render(FEISHU_CONTENT)));

    let (mut session, _) = render_session(FEISHU_COUNTER);
    let inc = find_button_action_id(counter.card.as_json(), "+1").expect("inc");
    results.push(("feishu:action:inc", session.apply_action(&inc)));

    let content = render(FEISHU_CONTENT);
    let (mut session, _) = render_session(FEISHU_CONTENT);
    let sel = find_tag_action_id(content.card.as_json(), "select_static").expect("sel");
    results.push((
        "feishu:action:sel=low",
        session.apply_interaction(Interaction {
            action_id: Some(sel),
            value: Some(string("low")),
            patch: None,
        }),
    ));

    let form_id = form_path(&content);
    let (mut session, _) = render_session(FEISHU_CONTENT);
    results.push((
        "feishu:submit:save",
        session.submit_form(
            &form_id,
            patch(vec![
                ("title", string("Login bug")),
                ("desc", string("Details")),
                ("points", number(5.0)),
                ("team", string("web")),
            ]),
        ),
    ));

    for (name, result) in results {
        validate_feishu(&result.card)
            .unwrap_or_else(|errors| panic!("{name} failed validation: {errors}"));
    }
}
