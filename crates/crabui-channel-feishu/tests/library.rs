//! Public-API tests for the Feishu component `LibrarySpec`.

use crabui_channel_feishu::{LibrarySpec, feishu_library};
use serde_json::{Value, json};

struct ExpectedProp {
    name: &'static str,
    kind: &'static str,
    required: bool,
}

struct ExpectedComponent {
    name: &'static str,
    signature: &'static str,
    description: &'static str,
    props: &'static [ExpectedProp],
}

const fn prop(name: &'static str, kind: &'static str, required: bool) -> ExpectedProp {
    ExpectedProp {
        name,
        kind,
        required,
    }
}

const ROOT_CHILDREN: &str = "(Header | Section | Markdown | Context | Fields | Divider | Quote | Code | List | Table | Image | Chart | Actions | TextInput | TextArea | NumberInput | Select | DatePicker | Form)[]";

const EXPECTED_COMPONENTS: &[ExpectedComponent] = &[
    ExpectedComponent {
        name: "Header",
        signature: "Header(text: string)",
        description: "The card title. Shown in the card header; use once, at the top of Root.",
        props: &[prop("text", "string", true)],
    },
    ExpectedComponent {
        name: "Section",
        signature: "Section(text: string)",
        description: "A body section. Supports Feishu markdown: **bold**, *italic*, links, lists, and code.",
        props: &[prop("text", "string", true)],
    },
    ExpectedComponent {
        name: "Markdown",
        signature: "Markdown(text: string)",
        description: "Multi-line Feishu markdown (headings, lists, bold, links, code).",
        props: &[prop("text", "string", true)],
    },
    ExpectedComponent {
        name: "Context",
        signature: "Context(text: string)",
        description: "Small, muted supporting text (timestamps, hints, captions).",
        props: &[prop("text", "string", true)],
    },
    ExpectedComponent {
        name: "Field",
        signature: "Field(label: string, value: string)",
        description: "A key/value pair shown inside Fields.",
        props: &[prop("label", "string", true), prop("value", "string", true)],
    },
    ExpectedComponent {
        name: "Fields",
        signature: "Fields(items: Field[])",
        description: "A compact key/value grid. Use for metadata, stats, or a summary.",
        props: &[prop("items", "Field[]", true)],
    },
    ExpectedComponent {
        name: "Divider",
        signature: "Divider()",
        description: "A horizontal separator line.",
        props: &[],
    },
    ExpectedComponent {
        name: "Quote",
        signature: "Quote(text: string)",
        description: "An emphasized block quotation.",
        props: &[prop("text", "string", true)],
    },
    ExpectedComponent {
        name: "Code",
        signature: "Code(text: string, language?: string)",
        description: r#"A fenced code block. Optional language, e.g. Code("npm start", "bash")."#,
        props: &[
            prop("text", "string", true),
            prop("language", "string", false),
        ],
    },
    ExpectedComponent {
        name: "List",
        signature: "List(items: string[], ordered?: boolean)",
        description: "A bulleted list; ordered=true for a numbered list.",
        props: &[
            prop("items", "string[]", true),
            prop("ordered", "boolean", false),
        ],
    },
    ExpectedComponent {
        name: "Table",
        signature: "Table(headers: string[], rows: string[][])",
        description: r#"A native table. headers are column titles; rows is an array of rows of cell strings. e.g. Table(["Task", "Owner"], [["Login fix", "Ada"]]). At most 5 tables per card."#,
        props: &[
            prop("headers", "string[]", true),
            prop("rows", "string[][]", true),
        ],
    },
    ExpectedComponent {
        name: "Image",
        signature: "Image(url: string, alt?: string)",
        description: "An image link. Feishu's img element and markdown images both require an uploaded img_key, not an arbitrary URL, so this renders a labelled markdown link instead.",
        props: &[prop("url", "string", true), prop("alt", "string", false)],
    },
    ExpectedComponent {
        name: "Chart",
        signature: "Chart(type: string, labels: string[], values: number[], title?: string, series?: string, xLabel?: string, yLabel?: string)",
        description: r#"A native Feishu chart (VChart). type is "bar", "line", "pie", or "area"; labels and values are parallel arrays. At most 5 charts per card."#,
        props: &[
            prop("type", "string", true),
            prop("labels", "string[]", true),
            prop("values", "number[]", true),
            prop("title", "string", false),
            prop("series", "string", false),
            prop("xLabel", "string", false),
            prop("yLabel", "string", false),
        ],
    },
    ExpectedComponent {
        name: "Option",
        signature: "Option(value: string, label: string)",
        description: "An option inside a Select.",
        props: &[prop("value", "string", true), prop("label", "string", true)],
    },
    ExpectedComponent {
        name: "TextInput",
        signature: "TextInput(label: string, value: $binding<string>, multiline?: boolean)",
        description: "A text field bound to a $variable. Inside Form it submits with the form; standalone it submits on Enter.",
        props: &[
            prop("label", "string", true),
            prop("value", "string", true),
            prop("multiline", "boolean", false),
        ],
    },
    ExpectedComponent {
        name: "TextArea",
        signature: "TextArea(label: string, value: $binding<string>)",
        description: "A multi-line text field bound to a $variable. Inside Form it submits with the form.",
        props: &[prop("label", "string", true), prop("value", "string", true)],
    },
    ExpectedComponent {
        name: "NumberInput",
        signature: "NumberInput(label: string, value: $binding<number>)",
        description: "A numeric field bound to a $variable.",
        props: &[prop("label", "string", true), prop("value", "number", true)],
    },
    ExpectedComponent {
        name: "Select",
        signature: "Select(name: string, value: $binding<string>, options: Option[])",
        description: "A single-select dropdown bound to a $variable.",
        props: &[
            prop("name", "string", true),
            prop("value", "string", true),
            prop("options", "Option[]", true),
        ],
    },
    ExpectedComponent {
        name: "DatePicker",
        signature: "DatePicker(label: string, value: $binding<string>)",
        description: "A date picker bound to a $variable holding YYYY-MM-DD.",
        props: &[prop("label", "string", true), prop("value", "string", true)],
    },
    ExpectedComponent {
        name: "Button",
        signature: "Button(label: string, action?: any, style?: string)",
        description: "A callback button. Runs its action when clicked. Optional style: \"primary\"/\"positive\" or \"danger\"/\"destructive\". Lives inside Actions.",
        props: &[
            prop("label", "string", true),
            prop("action", "any", false),
            prop("style", "string", false),
        ],
    },
    ExpectedComponent {
        name: "LinkButton",
        signature: "LinkButton(label: string, url: string)",
        description: "A button that opens a URL. Lives inside Actions.",
        props: &[prop("label", "string", true), prop("url", "string", true)],
    },
    ExpectedComponent {
        name: "Actions",
        signature: "Actions(items: (Button | LinkButton)[])",
        description: "A row of buttons (keep to 6 or fewer).",
        props: &[prop("items", "(Button | LinkButton)[]", true)],
    },
    ExpectedComponent {
        name: "Form",
        signature: "Form(title: string, submit: string, fields: (TextInput | TextArea | NumberInput | Select | DatePicker)[], action?: any)",
        description: "An inline form. Every field is submitted together; the callback carries action.form_value keyed by the bound $variable. e.g. Form(\"New task\", \"Create\", [TextInput(\"Title\", $title), Select(\"team\", $team, [Option(\"core\", \"Core\")])], Action([@Set($saved, \"yes\")])).",
        props: &[
            prop("title", "string", true),
            prop("submit", "string", true),
            prop(
                "fields",
                "(TextInput | TextArea | NumberInput | Select | DatePicker)[]",
                true,
            ),
            prop("action", "any", false),
        ],
    },
    ExpectedComponent {
        name: "Root",
        signature: "Root(children: (Header | Section | Markdown | Context | Fields | Divider | Quote | Code | List | Table | Image | Chart | Actions | TextInput | TextArea | NumberInput | Select | DatePicker | Form)[])",
        description: "The top-level container. Every program must define root = Root([...]). Everything renders into ONE Feishu card that updates in place.",
        props: &[prop("children", ROOT_CHILDREN, true)],
    },
];

fn object_keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .expect("value must be an object")
        .keys()
        .map(String::as_str)
        .collect()
}

fn expected_kind_schema(kind: &str) -> Value {
    if kind == "any" {
        return json!({});
    }
    if let Some(inner) = kind.strip_suffix("[]") {
        let items = if inner.starts_with('(') && inner.ends_with(')') {
            let names = inner[1..inner.len() - 1]
                .split(" | ")
                .map(|name| json!({ "$ref": format!("#/$defs/{name}") }))
                .collect::<Vec<_>>();
            json!({ "anyOf": names })
        } else if inner == "string" {
            json!({ "type": "string" })
        } else if inner == "number" {
            json!({ "type": "number" })
        } else {
            json!({ "$ref": format!("#/$defs/{inner}") })
        };
        return json!({ "type": "array", "items": items });
    }
    json!({ "type": kind })
}

fn expected_prop_schema(kind: &str) -> Value {
    if kind == "string[][]" {
        return json!({
            "type": "array",
            "items": { "type": "array", "items": { "type": "string" } }
        });
    }
    expected_kind_schema(kind)
}

#[test]
fn feishu_library_validates_with_exact_components_and_order() {
    let spec: LibrarySpec = feishu_library();
    let validated = spec.validate().expect("Feishu library must validate");

    assert_eq!(spec.root(), Some("Root"));
    assert_eq!(spec.id(), None);
    assert_eq!(spec.version(), None);
    assert_eq!(spec.component_groups(), None);

    let component_names: Vec<&str> = spec.components().map(|(name, _)| name).collect();
    let expected_names: Vec<&str> = EXPECTED_COMPONENTS.iter().map(|entry| entry.name).collect();
    assert_eq!(component_names, expected_names);
    assert_eq!(component_names.len(), 24);
    assert_eq!(
        component_names,
        [
            "Header",
            "Section",
            "Markdown",
            "Context",
            "Field",
            "Fields",
            "Divider",
            "Quote",
            "Code",
            "List",
            "Table",
            "Image",
            "Chart",
            "Option",
            "TextInput",
            "TextArea",
            "NumberInput",
            "Select",
            "DatePicker",
            "Button",
            "LinkButton",
            "Actions",
            "Form",
            "Root",
        ],
        "component order must match the first-party reference"
    );

    for expected in EXPECTED_COMPONENTS {
        let entry = spec
            .component(expected.name)
            .unwrap_or_else(|| panic!("missing component {}", expected.name));
        assert_eq!(
            entry.signature(),
            expected.signature,
            "stored signature for {}",
            expected.name
        );
        assert_eq!(
            entry.description(),
            Some(expected.description),
            "stored description for {}",
            expected.name
        );
        assert_eq!(
            validated.component_signature(expected.name),
            Some(expected.signature),
            "derived signature for {}",
            expected.name
        );
        assert_eq!(
            validated.component_description(expected.name),
            Some(expected.description),
            "derived description for {}",
            expected.name
        );
    }
    assert!(spec.functions().next().is_none());
    assert!(spec.actions().next().is_none());
    assert!(validated.component_signature("TextInput").is_some());
}

#[test]
fn feishu_library_schema_matches_reference_props_required_types_and_bindings() {
    let spec = feishu_library();
    let schema = spec.schema();
    assert_eq!(schema["type"], "object");

    let expected_names: Vec<&str> = EXPECTED_COMPONENTS.iter().map(|entry| entry.name).collect();
    assert_eq!(object_keys(&schema["properties"]), expected_names);
    for name in &expected_names {
        assert_eq!(
            schema["properties"][name],
            json!({ "$ref": format!("#/$defs/{name}") })
        );
    }
    assert_eq!(schema["required"], json!(expected_names));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(object_keys(&schema["$defs"]), expected_names);

    for expected in EXPECTED_COMPONENTS {
        let def = &schema["$defs"][expected.name];
        assert_eq!(def["type"], "object", "{} schema type", expected.name);
        assert_eq!(
            def["description"], expected.description,
            "{} schema description",
            expected.name
        );
        assert_eq!(
            def["additionalProperties"], false,
            "{} additionalProperties",
            expected.name
        );

        let prop_names: Vec<&str> = expected.props.iter().map(|prop| prop.name).collect();
        assert_eq!(
            object_keys(&def["properties"]),
            prop_names,
            "{} positional prop order",
            expected.name
        );
        for expected_prop in expected.props {
            let actual = &def["properties"][expected_prop.name];
            assert_eq!(
                actual,
                &expected_prop_schema(expected_prop.kind),
                "{}.{} schema",
                expected.name,
                expected_prop.name
            );
            assert!(
                actual.get("default").is_none(),
                "v0.1 Feishu library adds no defaults"
            );
        }

        let required: Vec<&str> = expected
            .props
            .iter()
            .filter(|prop| prop.required)
            .map(|prop| prop.name)
            .collect();
        if required.is_empty() {
            assert!(
                def.get("required").is_none(),
                "{} omits an empty required list",
                expected.name
            );
        } else {
            assert_eq!(
                def["required"],
                json!(required),
                "{} required props",
                expected.name
            );
        }

        assert!(
            !prop_names.contains(&"rules"),
            "{} must not declare a validation-rule prop",
            expected.name
        );
        for value in def["properties"]
            .as_object()
            .expect("properties object")
            .values()
        {
            assert!(
                value.get("enum").is_none(),
                "{} must not add enums not present in the reference",
                expected.name
            );
        }
    }
}

#[test]
fn binding_markers_live_in_signatures_not_schema() {
    // Binding markers live only in stored signatures; the schema types stay
    // plain strings/numbers so parser validation remains standard OpenUI.
    let spec = feishu_library();
    for name in [
        "TextInput",
        "TextArea",
        "NumberInput",
        "Select",
        "DatePicker",
    ] {
        let signature = spec.component(name).expect("component").signature();
        assert!(
            signature.contains("$binding<"),
            "{name} must retain its $binding marker"
        );
    }
    assert!(
        !spec.schema().to_string().contains("$binding"),
        "schema must not carry binding markers"
    );
}
