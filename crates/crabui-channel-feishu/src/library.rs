//! The Feishu/Lark Card JSON 2.0 component library.
//!
//! The vocabulary is re-expressed in Rust from the first-party
//! `SXongin/openui` `feat/channels-feishu` reference under ADR 0002. Component
//! declaration order, positional prop order, schemas, binding markers,
//! optionality, and model-facing descriptions follow that reference; v0.1 adds
//! no validation-rule props.

use crabui::LibrarySpec;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy)]
enum PropSchema {
    String,
    Number,
    Boolean,
    Any,
    StringArray,
    StringMatrix,
    NumberArray,
    ComponentArray(&'static str),
    UnionArray(&'static [&'static str]),
}

struct PropDef {
    name: &'static str,
    type_str: &'static str,
    schema: PropSchema,
    required: bool,
    binding: bool,
}

impl PropDef {
    const fn required(name: &'static str, type_str: &'static str, schema: PropSchema) -> Self {
        Self {
            name,
            type_str,
            schema,
            required: true,
            binding: false,
        }
    }

    const fn optional(name: &'static str, type_str: &'static str, schema: PropSchema) -> Self {
        Self {
            name,
            type_str,
            schema,
            required: false,
            binding: false,
        }
    }

    const fn bound(name: &'static str, type_str: &'static str, schema: PropSchema) -> Self {
        Self {
            name,
            type_str,
            schema,
            required: true,
            binding: true,
        }
    }
}

struct ComponentDef {
    name: &'static str,
    description: &'static str,
    props: &'static [PropDef],
}

use PropSchema::{
    Any, Boolean, ComponentArray, Number, NumberArray, StringArray, StringMatrix, UnionArray,
};

const BUTTON_ITEMS: &[&str] = &["Button", "LinkButton"];
const FORM_FIELDS: &[&str] = &[
    "TextInput",
    "TextArea",
    "NumberInput",
    "Select",
    "DatePicker",
];
const ROOT_CHILDREN: &[&str] = &[
    "Header",
    "Section",
    "Markdown",
    "Context",
    "Fields",
    "Divider",
    "Quote",
    "Code",
    "List",
    "Table",
    "Image",
    "Chart",
    "Actions",
    "TextInput",
    "TextArea",
    "NumberInput",
    "Select",
    "DatePicker",
    "Form",
];

const COMPONENTS: &[ComponentDef] = &[
    ComponentDef {
        name: "Header",
        description: "The card title. Shown in the card header; use once, at the top of Root.",
        props: &[PropDef::required("text", "string", PropSchema::String)],
    },
    ComponentDef {
        name: "Section",
        description: "A body section. Supports Feishu markdown: **bold**, *italic*, links, lists, and code.",
        props: &[PropDef::required("text", "string", PropSchema::String)],
    },
    ComponentDef {
        name: "Markdown",
        description: "Multi-line Feishu markdown (headings, lists, bold, links, code).",
        props: &[PropDef::required("text", "string", PropSchema::String)],
    },
    ComponentDef {
        name: "Context",
        description: "Small, muted supporting text (timestamps, hints, captions).",
        props: &[PropDef::required("text", "string", PropSchema::String)],
    },
    ComponentDef {
        name: "Field",
        description: "A key/value pair shown inside Fields.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::required("value", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "Fields",
        description: "A compact key/value grid. Use for metadata, stats, or a summary.",
        props: &[PropDef::required(
            "items",
            "Field[]",
            ComponentArray("Field"),
        )],
    },
    ComponentDef {
        name: "Divider",
        description: "A horizontal separator line.",
        props: &[],
    },
    ComponentDef {
        name: "Quote",
        description: "An emphasized block quotation.",
        props: &[PropDef::required("text", "string", PropSchema::String)],
    },
    ComponentDef {
        name: "Code",
        description: r#"A fenced code block. Optional language, e.g. Code("npm start", "bash")."#,
        props: &[
            PropDef::required("text", "string", PropSchema::String),
            PropDef::optional("language", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "List",
        description: "A bulleted list; ordered=true for a numbered list.",
        props: &[
            PropDef::required("items", "string[]", StringArray),
            PropDef::optional("ordered", "boolean", Boolean),
        ],
    },
    ComponentDef {
        name: "Table",
        description: r#"A native table. headers are column titles; rows is an array of rows of cell strings. e.g. Table(["Task", "Owner"], [["Login fix", "Ada"]]). At most 5 tables per card."#,
        props: &[
            PropDef::required("headers", "string[]", StringArray),
            PropDef::required("rows", "string[][]", StringMatrix),
        ],
    },
    ComponentDef {
        name: "Image",
        description: "An image link. Feishu's img element and markdown images both require an uploaded img_key, not an arbitrary URL, so this renders a labelled markdown link instead.",
        props: &[
            PropDef::required("url", "string", PropSchema::String),
            PropDef::optional("alt", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "Chart",
        description: r#"A native Feishu chart (VChart). type is "bar", "line", "pie", or "area"; labels and values are parallel arrays. At most 5 charts per card."#,
        props: &[
            PropDef::required("type", "string", PropSchema::String),
            PropDef::required("labels", "string[]", StringArray),
            PropDef::required("values", "number[]", NumberArray),
            PropDef::optional("title", "string", PropSchema::String),
            PropDef::optional("series", "string", PropSchema::String),
            PropDef::optional("xLabel", "string", PropSchema::String),
            PropDef::optional("yLabel", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "Option",
        description: "An option inside a Select.",
        props: &[
            PropDef::required("value", "string", PropSchema::String),
            PropDef::required("label", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "TextInput",
        description: "A text field bound to a $variable. Inside Form it submits with the form; standalone it submits on Enter.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::bound("value", "string", PropSchema::String),
            PropDef::optional("multiline", "boolean", Boolean),
        ],
    },
    ComponentDef {
        name: "TextArea",
        description: "A multi-line text field bound to a $variable. Inside Form it submits with the form.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::bound("value", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "NumberInput",
        description: "A numeric field bound to a $variable.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::bound("value", "number", Number),
        ],
    },
    ComponentDef {
        name: "Select",
        description: "A single-select dropdown bound to a $variable.",
        props: &[
            PropDef::required("name", "string", PropSchema::String),
            PropDef::bound("value", "string", PropSchema::String),
            PropDef::required("options", "Option[]", ComponentArray("Option")),
        ],
    },
    ComponentDef {
        name: "DatePicker",
        description: "A date picker bound to a $variable holding YYYY-MM-DD.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::bound("value", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "Button",
        description: "A callback button. Runs its action when clicked. Optional style: \"primary\"/\"positive\" or \"danger\"/\"destructive\". Lives inside Actions.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::optional("action", "any", Any),
            PropDef::optional("style", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "LinkButton",
        description: "A button that opens a URL. Lives inside Actions.",
        props: &[
            PropDef::required("label", "string", PropSchema::String),
            PropDef::required("url", "string", PropSchema::String),
        ],
    },
    ComponentDef {
        name: "Actions",
        description: "A row of buttons (keep to 6 or fewer).",
        props: &[PropDef::required(
            "items",
            "(Button | LinkButton)[]",
            UnionArray(BUTTON_ITEMS),
        )],
    },
    ComponentDef {
        name: "Form",
        description: "An inline form. Every field is submitted together; the callback carries action.form_value keyed by the bound $variable. e.g. Form(\"New task\", \"Create\", [TextInput(\"Title\", $title), Select(\"team\", $team, [Option(\"core\", \"Core\")])], Action([@Set($saved, \"yes\")])).",
        props: &[
            PropDef::required("title", "string", PropSchema::String),
            PropDef::required("submit", "string", PropSchema::String),
            PropDef::required(
                "fields",
                "(TextInput | TextArea | NumberInput | Select | DatePicker)[]",
                UnionArray(FORM_FIELDS),
            ),
            PropDef::optional("action", "any", Any),
        ],
    },
    ComponentDef {
        name: "Root",
        description: "The top-level container. Every program must define root = Root([...]). Everything renders into ONE Feishu card that updates in place.",
        props: &[PropDef::required(
            "children",
            "(Header | Section | Markdown | Context | Fields | Divider | Quote | Code | List | Table | Image | Chart | Actions | TextInput | TextArea | NumberInput | Select | DatePicker | Form)[]",
            UnionArray(ROOT_CHILDREN),
        )],
    },
];

fn schema_value(schema: PropSchema) -> Value {
    match schema {
        PropSchema::String => json!({ "type": "string" }),
        PropSchema::Number => json!({ "type": "number" }),
        PropSchema::Boolean => json!({ "type": "boolean" }),
        PropSchema::Any => json!({}),
        PropSchema::StringArray => json!({
            "type": "array",
            "items": { "type": "string" }
        }),
        PropSchema::StringMatrix => json!({
            "type": "array",
            "items": { "type": "array", "items": { "type": "string" } }
        }),
        PropSchema::NumberArray => json!({
            "type": "array",
            "items": { "type": "number" }
        }),
        PropSchema::ComponentArray(name) => json!({
            "type": "array",
            "items": { "$ref": format!("#/$defs/{name}") }
        }),
        PropSchema::UnionArray(names) => {
            let options = names
                .iter()
                .map(|name| json!({ "$ref": format!("#/$defs/{name}") }))
                .collect::<Vec<_>>();
            json!({
                "type": "array",
                "items": { "anyOf": options }
            })
        }
    }
}

fn build_signature(component: &ComponentDef) -> String {
    let mut parameters = Vec::with_capacity(component.props.len());
    for prop in component.props {
        let optional = if prop.required { "" } else { "?" };
        let type_str = if prop.binding {
            format!("$binding<{}>", prop.type_str)
        } else {
            prop.type_str.to_owned()
        };
        parameters.push(format!("{}{optional}: {type_str}", prop.name));
    }
    format!("{}({})", component.name, parameters.join(", "))
}

fn build_definition(component: &ComponentDef) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for prop in component.props {
        properties.insert(prop.name.to_owned(), schema_value(prop.schema));
        if prop.required {
            required.push(Value::String(prop.name.to_owned()));
        }
    }

    let mut definition = Map::new();
    definition.insert("type".to_owned(), json!("object"));
    definition.insert("properties".to_owned(), Value::Object(properties));
    if !required.is_empty() {
        definition.insert("required".to_owned(), Value::Array(required));
    }
    definition.insert("additionalProperties".to_owned(), json!(false));
    definition.insert("description".to_owned(), json!(component.description));
    Value::Object(definition)
}

fn library_value() -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    let mut definitions = Map::new();
    let mut components = Map::new();

    for component in COMPONENTS {
        properties.insert(
            component.name.to_owned(),
            json!({ "$ref": format!("#/$defs/{}", component.name) }),
        );
        required.push(Value::String(component.name.to_owned()));
        definitions.insert(component.name.to_owned(), build_definition(component));

        let mut entry = Map::new();
        entry.insert(
            "signature".to_owned(),
            Value::String(build_signature(component)),
        );
        entry.insert(
            "description".to_owned(),
            Value::String(component.description.to_owned()),
        );
        components.insert(component.name.to_owned(), Value::Object(entry));
    }

    let mut schema = Map::new();
    schema.insert(
        "$schema".to_owned(),
        json!("https://json-schema.org/draft/2020-12/schema"),
    );
    schema.insert("type".to_owned(), json!("object"));
    schema.insert("properties".to_owned(), Value::Object(properties));
    schema.insert("required".to_owned(), Value::Array(required));
    schema.insert("additionalProperties".to_owned(), json!(false));
    schema.insert("$defs".to_owned(), Value::Object(definitions));

    let mut spec = Map::new();
    spec.insert("root".to_owned(), json!("Root"));
    spec.insert("components".to_owned(), Value::Object(components));
    spec.insert("schema".to_owned(), Value::Object(schema));
    Value::Object(spec)
}

/// Returns the Feishu/Lark Card JSON 2.0 component `LibrarySpec`.
///
/// The spec exposes the exact 24-component reference vocabulary: `Header`,
/// `Section`, `Markdown`, `Context`, `Field`, `Fields`, `Divider`, `Quote`,
/// `Code`, `List`, `Table`, `Image`, `Chart`, `Option`, `TextInput`,
/// `TextArea`, `NumberInput`, `Select`, `DatePicker`, `Button`, `LinkButton`,
/// `Actions`, `Form`, and the `Root` entry component. It validates cleanly with
/// [`LibrarySpec::validate`] and adds no validation-rule props.
pub fn feishu_library() -> LibrarySpec {
    LibrarySpec::from_json_value(library_value())
        .expect("the built-in Feishu library spec must deserialize")
}
