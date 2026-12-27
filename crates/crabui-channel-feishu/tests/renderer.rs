//! Public-API tests for Feishu Card JSON 2.0 rendering and goldens.

#[allow(dead_code)]
mod common;

use common::read_golden;
use crabui_channel_feishu::{
    FeishuChannel, FeishuConfig, MessageRecord, Number, Object, RenderResult, Value as CoreValue,
    validate_feishu,
};
use serde_json::Value;

const CONTENT_SOURCE: &str = r#"$issues = 8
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

const CONTROLS_SOURCE: &str = r#"$name = "Ada"
$note = ""
$points = 3
$due = "2026-08-01"
$priority = "high"
$empty = ""
h1 = Header("Controls")
h2 = Header("Skipped")
ti = TextInput("Name", $name, true)
ta = TextArea("Note", $note)
ni = NumberInput("Points", $points)
dp = DatePicker("Due", $due)
sel = Select("priority", $priority, [Option("high", "High"), Option("low", "Low")])
skip = Select("empty", $empty, [])
b1 = Button("Primary", Action([@Set($priority, "low")]), "positive")
b2 = Button("Danger", Action([@Set($priority, "high")]), "destructive")
b3 = Button("Plain")
link = LinkButton("Docs", "https://example.com/docs")
row = Actions([b1, b2, b3, link, ti])
root = Root([h1, h2, ti, ta, ni, dp, sel, skip, row])
"#;

const FORM_SOURCE: &str = r#"$title = ""
$desc = ""
$points = 3
$team = "core"
$due = ""
$when = "2026-09-01"
frm = Form("New task", "", [TextInput("Title", $title), TextArea("Description", $desc), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")]), DatePicker("Due", $due), DatePicker("When", $when)])
root = Root([frm])
"#;

fn channel() -> FeishuChannel {
    FeishuChannel::new(FeishuConfig::default()).expect("channel constructs")
}

fn render(source: &str) -> RenderResult {
    let (_, result) = channel().open_ready(&MessageRecord::new(source));
    result
}

fn assert_golden(result: &RenderResult, name: &str) {
    let expected: Value =
        serde_json::from_str(&read_golden(name)).expect("golden file is valid JSON");
    assert_eq!(result.card.as_json(), &expected, "card differs from {name}");
}

#[test]
fn card_content_golden_matches_reference_mapping() {
    let result = render(CONTENT_SOURCE);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_golden(&result, "card-content.json");
    assert_eq!(result.card.fallback_text(), "Sprint status");
}

#[test]
fn card_controls_golden_matches_reference_mapping() {
    let result = render(CONTROLS_SOURCE);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_golden(&result, "card-controls.json");
    assert_eq!(result.card.fallback_text(), "Controls");
}

#[test]
fn card_form_golden_matches_reference_mapping() {
    let result = render(FORM_SOURCE);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_golden(&result, "card-form.json");
    assert_eq!(result.card.fallback_text(), "…");
}

#[test]
fn card_fallback_golden_uses_neutral_empty_body() {
    let result = render("root = Root([])");
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_golden(&result, "card-fallback.json");
    assert_eq!(result.card.fallback_text(), "…");
}

#[test]
fn fields_truncate_to_five_and_omit_empty() {
    let source = r#"root = Root([Fields([Field("One", "1"), Field("Two", "2"), Field("Three", "3"), Field("Four", "4"), Field("Five", "5"), Field("Six", "6")])])
"#;
    let result = render(source);
    let elements = result.card.as_json()["body"]["elements"]
        .as_array()
        .expect("elements");
    assert_eq!(elements.len(), 1);
    let columns = elements[0]["columns"].as_array().expect("columns");
    assert_eq!(columns.len(), 5);
    assert_eq!(columns[4]["elements"][0]["content"], "**Five**\n5");

    let empty = render("root = Root([Fields([])])");
    assert_eq!(
        empty.card.as_json()["body"]["elements"][0]["tag"],
        "markdown"
    );
    assert_eq!(empty.card.as_json()["body"]["elements"][0]["content"], "…");
}

#[test]
fn table_normalizes_headers_rows_and_clamps_page_size() {
    let source = r#"root = Root([Table([], [["a", "b", "c"], [], ["d"]]), Table(["Only"], [])])
"#;
    let result = render(source);
    let elements = result.card.as_json()["body"]["elements"]
        .as_array()
        .expect("elements");
    let table = &elements[0];
    assert_eq!(table["page_size"], 3);
    let columns = table["columns"].as_array().expect("columns");
    assert_eq!(columns.len(), 3);
    assert_eq!(columns[0]["display_name"], "Column 1");
    assert_eq!(columns[2]["display_name"], "Column 3");
    assert_eq!(columns[0]["name"], "c0");
    let rows = table["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["c0"], "a");
    assert_eq!(rows[0]["c2"], "c");
    assert_eq!(rows[1]["c0"], "");
    assert_eq!(rows[1]["c1"], "");
    assert_eq!(rows[1]["c2"], "");
    assert_eq!(rows[2]["c0"], "d");
    assert_eq!(rows[2]["c1"], "");
    assert_eq!(rows[2]["c2"], "");

    let empty_rows = &elements[1];
    assert_eq!(empty_rows["page_size"], 1);

    let many_rows: Vec<String> = (0..12).map(|i| format!("[[\"r{i}\"]]")).collect();
    let source = format!("root = Root([Table([\"H\"], [{}])])\n", many_rows.join(","));
    let clamped = render(&source);
    assert_eq!(
        clamped.card.as_json()["body"]["elements"][0]["page_size"],
        10
    );
}

#[test]
fn chart_variants_and_missing_values_render_deterministic_element_ids() {
    let source = r#"root = Root([
  Chart("bar", ["A", "B"], [1, 2], "Bars"),
  Chart("line", ["A"], [3]),
  Chart("area", ["A", "B"], [1]),
  Chart("pie", ["X", "Y"], [4, 5], "Pie"),
  Chart("unknown", ["A"], [7]),
  Chart("bar", [], [])
])
"#;
    let result = render(source);
    let elements = result.card.as_json()["body"]["elements"]
        .as_array()
        .expect("elements");
    assert_eq!(elements.len(), 6);
    let ids = elements
        .iter()
        .map(|element| {
            element["element_id"]
                .as_str()
                .expect("chart element_id")
                .to_owned()
        })
        .collect::<Vec<_>>();
    for id in &ids {
        assert!(!id.is_empty());
        assert!(id.len() <= 20, "element_id too long: {id}");
    }
    let unique = ids.iter().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique.len(), ids.len());

    assert_eq!(elements[0]["chart_spec"]["type"], "bar");
    assert_eq!(elements[0]["chart_spec"]["title"]["text"], "Bars");
    assert_eq!(elements[1]["chart_spec"]["type"], "line");
    assert!(elements[1]["chart_spec"].get("title").is_none());
    assert_eq!(elements[2]["chart_spec"]["type"], "area");
    let values = elements[2]["chart_spec"]["data"][0]["values"]
        .as_array()
        .expect("values");
    assert_eq!(values.len(), 2);
    assert_eq!(values[1]["value"], 0);
    assert_eq!(elements[3]["chart_spec"]["type"], "pie");
    assert_eq!(elements[3]["chart_spec"]["categoryField"], "category");
    assert_eq!(elements[3]["chart_spec"]["valueField"], "value");
    assert_eq!(elements[4]["chart_spec"]["type"], "bar");
    assert_eq!(
        elements[5]["chart_spec"]["data"][0]["values"],
        Value::Array(vec![])
    );

    let again = render(source);
    assert_eq!(result.card.as_json(), again.card.as_json());
}

#[test]
fn fallback_text_sanitizes_truncates_and_uses_neutral_default() {
    let text = "## Heading\n- bullet *em* > quote".repeat(20);
    let source = format!("root = Root([Markdown({text:?})])\n");
    let result = render(&source);
    let fallback = result.card.fallback_text();
    assert_eq!(
        fallback,
        "Heading bullet em quote "
            .repeat(20)
            .trim()
            .chars()
            .take(200)
            .collect::<String>()
    );
    assert!(fallback.chars().count() <= 200);
    assert!(!fallback.contains('#'));
    assert!(!fallback.contains('*'));

    let unicode = "😀".repeat(250);
    let source = format!("root = Root([Header({unicode:?})])\n");
    let result = render(&source);
    assert_eq!(result.card.fallback_text().chars().count(), 200);

    let empty = render("root = Root([Section(\"\")])");
    assert_eq!(empty.card.fallback_text(), "…");

    let from_text = render("root = Root([Context(\"Updated just now\")])");
    assert_eq!(from_text.card.fallback_text(), "Updated just now");
}

#[test]
fn body_is_capped_at_two_hundred_elements() {
    let sections = (0..205)
        .map(|i| format!("Section(\"line {i}\")"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("root = Root([{sections}])\n");
    let result = render(&source);
    let elements = result.card.as_json()["body"]["elements"]
        .as_array()
        .expect("elements");
    assert_eq!(elements.len(), 200);
    assert_eq!(elements[199]["content"], "line 199");
}

#[test]
fn data_only_components_emit_nothing_outside_containers() {
    let source = r#"$x = ""
root = Root([Field("A", "B"), Option("v", "L"), Button("Go"), LinkButton("Docs", "https://example.com")])
"#;
    let result = render(source);
    assert_eq!(
        result.card.as_json()["body"]["elements"]
            .as_array()
            .expect("elements")
            .len(),
        1
    );
    assert_eq!(result.card.as_json()["body"]["elements"][0]["content"], "…");
}

#[test]
fn smaller_component_variants_follow_reference_fallbacks() {
    let source = r#"$count = 3
$due = ""
$pick = ""
u = TextInput("Unbound", "literal")
n = NumberInput("Count", $count)
s = Select("pick", $pick, [])
d = DatePicker("Due", $due)
img = Image("https://example.com/a.png")
code = Code("echo hi")
list = List(["a", "b"])
root = Root([u, n, s, d, img, code, list])
"#;
    let result = render(source);
    let elements = result.card.as_json()["body"]["elements"]
        .as_array()
        .expect("elements");
    assert_eq!(elements.len(), 5);
    assert_eq!(elements[0]["tag"], "input");
    assert_eq!(elements[0]["name"], "count");
    assert_eq!(elements[0]["behaviors"][0]["value"]["kind"], "number");
    assert_eq!(elements[1]["tag"], "date_picker");
    assert_eq!(elements[1]["placeholder"]["content"], "Due");
    assert!(elements[1].get("initial_date").is_none());
    assert_eq!(elements[2]["content"], "[image](https://example.com/a.png)");
    assert_eq!(elements[3]["content"], "```\necho hi\n```");
    assert_eq!(elements[4]["content"], "- a\n- b");
}

#[test]
fn form_skips_select_without_options_or_bound_target() {
    let source = r#"$title = ""
$team = "core"
$points = 3
frm = Form("New task", "Create", [TextInput("Title", $title), Select("team", $team, []), Select("unbound", "literal", [Option("core", "Core")]), NumberInput("Points", $points)])
root = Root([frm])
"#;
    let channel = channel();
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let form = &opened.card.as_json()["body"]["elements"][0];
    assert_eq!(form["tag"], "form");
    let elements = form["elements"].as_array().expect("form elements");
    assert_eq!(elements.len(), 3, "{elements:?}");
    assert_eq!(
        elements
            .iter()
            .filter(|element| element["tag"] == "select_static")
            .count(),
        0
    );
    assert_eq!(elements[0]["tag"], "input");
    assert_eq!(elements[0]["name"], "title");
    assert_eq!(elements[1]["tag"], "input");
    assert_eq!(elements[1]["name"], "points");
    assert_eq!(elements[2]["tag"], "button");
    assert_eq!(elements[2]["form_action_type"], "submit");
    assert_eq!(elements[2]["name"], "root.children[0]");
    validate_feishu(&opened.card).expect("form card validates");

    let mut patch = Object::new();
    patch.insert("title", CoreValue::String("Login bug".to_owned()));
    patch.insert(
        "points",
        CoreValue::Number(Number::new(5.0).expect("finite")),
    );
    let submitted = session.submit_form("root.children[0]", patch);
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    let form = &submitted.card.as_json()["body"]["elements"][0];
    let elements = form["elements"].as_array().expect("form elements");
    assert_eq!(elements[0]["default_value"], "Login bug");
    assert_eq!(elements[1]["default_value"], "5");
    assert_eq!(
        elements
            .iter()
            .filter(|element| element["tag"] == "select_static")
            .count(),
        0
    );
    validate_feishu(&submitted.card).expect("submitted form card validates");
}

#[test]
fn name_collision_returns_neutral_card_and_one_shot_render_error() {
    let duplicate_field = r#"$x = ""
a = TextInput("A", $x)
b = TextInput("B", $x)
root = Root([a, b])
"#;
    let result = render(duplicate_field);
    assert_golden(&result, "card-collision.json");
    assert_eq!(result.card.fallback_text(), "…");
    assert!(result.forms.is_empty());
    let render_error = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code() == "render-error")
        .expect("render-error diagnostic");
    assert_eq!(
        render_error.source(),
        crabui_channel_feishu::DiagnosticSource::Runtime
    );

    let channel = channel();
    let (session, opened) = channel.open_ready(&MessageRecord::new(duplicate_field));
    assert!(
        opened
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "render-error")
    );
    assert!(
        session
            .snapshot()
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.code() != "render-error")
    );

    let path_collision = r#"$root = ""
root = Form("Title", "Submit", [TextInput("Field", $root)])
"#;
    let collision = render(path_collision);
    assert_golden(&collision, "card-collision.json");
    assert!(
        collision
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code() == "render-error")
    );

    let clean = render("root = Root([Section(\"ok\")])");
    assert!(
        clean
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "render-error")
    );
}

#[test]
fn feishu_card_serializes_and_converts_to_json() {
    let result = render(CONTENT_SOURCE);
    let serialized = serde_json::to_value(&result.card).expect("card serializes");
    assert_eq!(&serialized, result.card.as_json());
    let expected = serialized.clone();
    assert_eq!(result.card.clone().into_json(), expected);
}
