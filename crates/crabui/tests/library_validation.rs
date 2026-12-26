//! Public-API tests for OpenUI 1.0 `LibrarySpec` validation and
//! `ValidatedLibrary`.

#[allow(dead_code)]
mod common;

use std::mem::size_of;

use crabui::library::{LibrarySpec, SpecErrors, ValidatedLibrary};
use serde_json::{Value, json};

fn validate(value: Value) -> Result<ValidatedLibrary, SpecErrors> {
    LibrarySpec::from_json_value(value)
        .expect("test JSON must have a valid spec shape")
        .validate()
}

fn error_pairs(errors: &SpecErrors) -> Vec<(&str, &str)> {
    errors
        .iter()
        .map(|error| (error.code(), error.path()))
        .collect()
}

fn assert_send_sync<T: Send + Sync>() {}

fn valid_base_spec() -> Value {
    json!({
        "id": "base",
        "version": "1.2.3",
        "root": "Card",
        "schema": {
            "properties": {
                "Button": {"$ref": "#/$defs/Button"},
                "Card": {"$ref": "#/$defs/Card"}
            },
            "$defs": {
                "Button": {
                    "type": "object",
                    "description": "A button",
                    "properties": {
                        "label": {"type": "string"},
                        "action": {"$ref": "#/$defs/ActionExpression"},
                        "share": {
                            "anyOf": [
                                {"$ref": "#/$defs/CopyToClipboard"},
                                {"$ref": "#/$defs/OpenUrl"}
                            ]
                        },
                        "children": {
                            "type": "array",
                            "items": {"anyOf": [{"$ref": "#/$defs/Card"}]}
                        }
                    },
                    "required": ["label"]
                },
                "Card": {
                    "type": "object",
                    "properties": {
                        "children": {
                            "type": "array",
                            "items": {"anyOf": [{"$ref": "#/$defs/Button"}]}
                        }
                    },
                    "required": ["children"]
                },
                "ActionExpression": {
                    "anyOf": [
                        {
                            "type": "object",
                            "properties": {"type": {"type": "string"}}
                        }
                    ]
                },
                "CopyToClipboard": {
                    "type": "object",
                    "properties": {"text": {"type": "string"}},
                    "required": ["text"]
                },
                "OpenUrl": {
                    "type": "object",
                    "properties": {"url": {"type": "string"}},
                    "required": ["url"]
                }
            },
            "functions": {},
            "actions": {
                "CopyToClipboard": {
                    "description": "Copy text",
                    "params": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"]
                    }
                }
            }
        },
        "components": {
            "Button": {"signature": "Button()", "description": "Stored button"},
            "Card": {"signature": "Card()", "description": "Stored card"}
        },
        "actions": {
            "CopyToClipboard": {"signature": "CopyToClipboard()", "description": "Stored action"}
        }
    })
}

fn schema_mut(value: &mut Value) -> &mut serde_json::Map<String, Value> {
    value["schema"].as_object_mut().expect("schema object")
}

#[test]
fn fixture_library_validates_with_schema_derived_signatures() {
    let spec = LibrarySpec::from_json_str(&common::load_library_text())
        .expect("fixture library must parse");
    let validated = spec.validate().expect("fixture library must validate");

    assert_eq!(validated.id(), Some("fixtures"));
    assert_eq!(validated.version(), Some("1.0.0"));
    assert_eq!(validated.root(), Some("Stack"));

    assert_eq!(
        validated.component_signature("Stack"),
        Some(
            "Stack(children: (Stack | Card | Text | Tag | Metric | Button | Form | Input | Select | SelectItem | Table | Col)[], direction?: \"row\" | \"column\")"
        )
    );
    assert_eq!(
        validated.component_signature("Text"),
        Some("Text(text: string, variant?: \"body\" | \"heading\")")
    );
    assert_eq!(
        validated.component_signature("Metric"),
        Some("Metric(label: string, value: number)")
    );
    assert_eq!(
        validated.component_signature("Button"),
        Some(
            "Button(label: string, action?: ActionExpression, variant?: \"primary\" | \"secondary\", share?: @CopyToClipboard | @OpenUrl)"
        )
    );
    assert_eq!(
        validated.component_signature("Input"),
        Some("Input(name: string, placeholder?: string, value?: $binding<string>, rules?: {})")
    );
    assert_eq!(
        validated.component_signature("Select"),
        Some("Select(name: string, items: SelectItem[], value?: $binding<string>)")
    );
    assert_eq!(
        validated.component_signature("Col"),
        Some("Col(label: string, data?: any[])")
    );
    assert_eq!(
        validated.component_description("Text"),
        Some("A run of text")
    );
    assert_eq!(
        validated.function_signature("Upper"),
        Some("Upper(text: string) → string")
    );
    assert_eq!(
        validated.function_description("Upper"),
        Some("The text in upper case")
    );
    assert_eq!(
        validated.action_signature("CopyToClipboard"),
        Some("CopyToClipboard(text: string)")
    );
    assert_eq!(
        validated.action_description("CopyToClipboard"),
        Some("Copies text to the clipboard")
    );

    assert_eq!(validated.component_signature("Missing"), None);
    assert_eq!(validated.component_description("Missing"), None);
    assert_eq!(validated.function_signature("Missing"), None);
    assert_eq!(validated.action_signature("Missing"), None);
}

#[test]
fn schema_wins_over_stale_stored_signatures_and_descriptions() {
    let value = json!({
        "id": "demo",
        "version": "2.0.0",
        "root": "Button",
        "schema": {
            "properties": {
                "Button": {"$ref": "#/$defs/Button"},
                "Label": {"$ref": "#/$defs/Label"}
            },
            "$defs": {
                "Button": {
                    "type": "object",
                    "description": "Schema button",
                    "properties": {
                        "label": {"type": "string"},
                        "count": {"type": "number"},
                        "value": {"type": "number"}
                    },
                    "required": ["label", "count"]
                },
                "Label": {
                    "type": "object",
                    "properties": {"text": {"type": "string"}},
                    "required": ["text"]
                }
            },
            "functions": {
                "Format": {
                    "description": "Schema formatter",
                    "params": {
                        "type": "object",
                        "properties": {"value": {"type": "string"}},
                        "required": ["value"]
                    },
                    "returns": {"type": "boolean"}
                }
            },
            "actions": {
                "Export": {
                    "params": {
                        "type": "object",
                        "properties": {"target": {"type": "string"}},
                        "required": ["target"]
                    }
                }
            }
        },
        "components": {
            "Button": {
                "signature": "Button(label: number, count: text, stale: boolean, value?: $binding<string>)",
                "description": "Stored button"
            },
            "Label": {
                "signature": "Label(wrong: boolean)",
                "description": "Stored label"
            }
        },
        "functions": {
            "Format": {
                "signature": "Format(x: number) → number",
                "description": "Stored formatter"
            }
        },
        "actions": {
            "Export": {
                "signature": "Export(x: number)",
                "description": "Stored export"
            }
        }
    });

    let validated = validate(value).expect("stale stored data must not reject a valid schema");
    assert_eq!(validated.id(), Some("demo"));
    assert_eq!(validated.version(), Some("2.0.0"));
    assert_eq!(validated.root(), Some("Button"));

    assert_eq!(
        validated.component_signature("Button"),
        Some("Button(label: string, count: number, value?: $binding<number>)")
    );
    assert_eq!(
        validated.component_description("Button"),
        Some("Schema button")
    );
    assert_eq!(
        validated.component_signature("Label"),
        Some("Label(text: string)")
    );
    assert_eq!(
        validated.component_description("Label"),
        Some("Stored label")
    );
    assert_eq!(
        validated.function_signature("Format"),
        Some("Format(value: string) → boolean")
    );
    assert_eq!(
        validated.function_description("Format"),
        Some("Schema formatter")
    );
    assert_eq!(
        validated.action_signature("Export"),
        Some("Export(target: string)")
    );
    assert_eq!(
        validated.action_description("Export"),
        Some("Stored export")
    );
}

#[test]
fn validated_library_is_cloneable_send_sync_and_debug() {
    assert_send_sync::<ValidatedLibrary>();
    assert_eq!(size_of::<ValidatedLibrary>(), size_of::<*const ()>());

    let validated = validate(valid_base_spec()).expect("base spec must validate");
    let clone = validated.clone();
    assert_eq!(clone.id(), validated.id());
    assert_eq!(clone.version(), validated.version());
    assert_eq!(clone.root(), validated.root());
    assert_eq!(
        clone.component_signature("Button"),
        validated.component_signature("Button")
    );
    assert!(format!("{validated:?}").contains("ValidatedLibrary"));
}

#[test]
fn validation_collects_names_reserved_root_and_group_errors() {
    let value = json!({
        "root": "MissingRoot",
        "schema": {
            "properties": {
                "good": {"$ref": "#/$defs/good"},
                "Query": {"$ref": "#/$defs/Query"},
                "Valid": {"$ref": "#/$defs/Valid"}
            },
            "$defs": {
                "good": {"type": "object", "properties": {}},
                "Query": {"type": "object", "properties": {}},
                "Valid": {"type": "object", "properties": {}}
            },
            "functions": {
                "Count": {
                    "params": {"type": "object", "properties": {}},
                    "returns": {"type": "string"}
                },
                "lowerFn": {
                    "params": {"type": "object", "properties": {}},
                    "returns": {"type": "string"}
                }
            },
            "actions": {
                "Set": {
                    "params": {"type": "object", "properties": {}}
                },
                "badAct": {
                    "params": {"type": "object", "properties": {}}
                }
            }
        },
        "components": {
            "good": {"signature": "good()"},
            "Query": {"signature": "Query()"},
            "Valid": {"signature": "Valid()"}
        },
        "componentGroups": [
            {"name": "Main", "components": ["Valid", "Nope"]}
        ],
        "functions": {
            "Count": {"signature": "Count()"},
            "lowerFn": {"signature": "lowerFn()"}
        },
        "actions": {
            "Set": {"signature": "Set()"},
            "badAct": {"signature": "badAct()"}
        }
    });

    let errors = validate(value).expect_err("invalid names and references must fail");
    assert_eq!(
        error_pairs(&errors),
        vec![
            ("invalid-name", "/components/good"),
            ("reserved-name", "/components/Query"),
            ("reserved-name", "/functions/Count"),
            ("invalid-name", "/functions/lowerFn"),
            ("reserved-name", "/actions/Set"),
            ("invalid-name", "/actions/badAct"),
            ("missing-component", "/root"),
            ("missing-component", "/componentGroups/0/components/1"),
        ]
    );
}

#[test]
fn validation_enforces_required_before_optional_in_props_and_params() {
    let value = json!({
        "schema": {
            "properties": {
                "Card": {"$ref": "#/$defs/Card"},
                "Escape": {"$ref": "#/$defs/Escape"}
            },
            "$defs": {
                "Card": {
                    "type": "object",
                    "properties": {
                        "req": {"type": "string"},
                        "def": {"type": "string", "default": "x"},
                        "last": {"type": "string"}
                    },
                    "required": ["req", "def", "last"]
                },
                "Escape": {
                    "type": "object",
                    "properties": {
                        "opt": {"type": "string"},
                        "x/y~z": {"type": "string"}
                    },
                    "required": ["x/y~z"]
                }
            },
            "functions": {
                "Fn": {
                    "params": {
                        "type": "object",
                        "properties": {
                            "opt": {"type": "string"},
                            "req": {"type": "string"}
                        },
                        "required": ["req"]
                    },
                    "returns": {"type": "string"}
                }
            },
            "actions": {
                "Act": {
                    "params": {
                        "type": "object",
                        "properties": {
                            "opt": {"type": "string"},
                            "req": {"type": "string"}
                        },
                        "required": ["req"]
                    }
                }
            }
        },
        "components": {
            "Card": {"signature": "Card()"},
            "Escape": {"signature": "Escape()"}
        },
        "functions": {"Fn": {"signature": "Fn()"}},
        "actions": {"Act": {"signature": "Act()"}}
    });

    let errors = validate(value).expect_err("required props after optional must fail");
    assert_eq!(
        error_pairs(&errors),
        vec![
            (
                "required-after-optional",
                "/schema/$defs/Card/properties/last"
            ),
            (
                "required-after-optional",
                "/schema/$defs/Escape/properties/x~1y~0z"
            ),
            (
                "required-after-optional",
                "/schema/functions/Fn/params/properties/req"
            ),
            (
                "required-after-optional",
                "/schema/actions/Act/params/properties/req"
            ),
        ]
    );
}

#[test]
fn required_prop_with_default_renders_as_optional() {
    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["properties"] = json!({
        "label": {"type": "string"},
        "withDefault": {"type": "string", "default": "fallback"},
        "optional": {"type": "boolean"}
    });
    schema_mut(&mut value)["$defs"]["Button"]["required"] = json!(["label", "withDefault"]);
    value["components"]["Button"]["signature"] = json!("Button()");
    let validated = validate(value).expect("default counts as optional for order and signature");
    assert_eq!(
        validated.component_signature("Button"),
        Some("Button(label: string, withDefault?: string, optional?: boolean)")
    );
}

#[test]
fn validation_reports_schema_shape_and_entry_mismatches() {
    let non_object =
        validate(json!({"schema": [], "components": {}})).expect_err("schema must be an object");
    assert_eq!(
        error_pairs(&non_object),
        vec![("invalid-schema", "/schema")]
    );

    let missing_maps = validate(json!({"schema": {}, "components": {}}))
        .expect_err("schema must have properties and $defs");
    assert_eq!(
        error_pairs(&missing_maps),
        vec![
            ("invalid-schema", "/schema/properties"),
            ("invalid-schema", "/schema/$defs"),
        ]
    );

    let mut value = valid_base_spec();
    value["components"]["Ghost"] = json!({"signature": "Ghost()"});
    schema_mut(&mut value)["properties"]["Missing"] = json!({"$ref": "#/$defs/Missing"});
    schema_mut(&mut value)["$defs"]["Missing"] = json!({"type": "object", "properties": {}});
    let mismatch = validate(value).expect_err("stored and schema component names must match");
    assert_eq!(
        error_pairs(&mismatch),
        vec![
            ("invalid-schema", "/components/Ghost"),
            ("invalid-schema", "/components/Missing"),
        ]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"] = json!("not an object");
    let bad_def = validate(value).expect_err("component $defs entry must be an object");
    assert_eq!(
        error_pairs(&bad_def),
        vec![("invalid-schema", "/schema/$defs/Button")]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["functions"] = json!({
        "Fn": {
            "params": "oops"
        }
    });
    value["functions"] = json!({"Fn": {"signature": "Fn()"}});
    let bad_function = validate(value).expect_err("function params and returns must be schemas");
    assert_eq!(
        error_pairs(&bad_function),
        vec![
            ("invalid-schema", "/schema/functions/Fn/params"),
            ("invalid-schema", "/schema/functions/Fn/returns"),
        ]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["actions"]["CopyToClipboard"] = json!({
        "description": "Copy text"
    });
    let bad_action = validate(value).expect_err("action params must be present");
    assert_eq!(
        error_pairs(&bad_action),
        vec![("invalid-schema", "/schema/actions/CopyToClipboard/params")]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["required"] = json!(["label", "nope"]);
    let unknown_required = validate(value).expect_err("required names must be schema props");
    assert_eq!(
        error_pairs(&unknown_required),
        vec![("invalid-schema", "/schema/$defs/Button/required/1")]
    );
}

#[test]
fn validation_requires_component_def_type_object() {
    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]
        .as_object_mut()
        .expect("Button def")
        .remove("type");
    let missing_type =
        validate(value).expect_err("component $defs schema must declare type object");
    assert_eq!(
        error_pairs(&missing_type),
        vec![("invalid-schema", "/schema/$defs/Button/type")]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["type"] = json!(5);
    let non_string_type =
        validate(value).expect_err("component $defs type must be the string object");
    assert_eq!(
        error_pairs(&non_string_type),
        vec![("invalid-schema", "/schema/$defs/Button/type")]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["type"] = json!("string");
    let wrong_type = validate(value).expect_err("component $defs type must be object");
    assert_eq!(
        error_pairs(&wrong_type),
        vec![("invalid-schema", "/schema/$defs/Button/type")]
    );
}

#[test]
fn validation_requires_call_params_type_object() {
    let mut value = valid_base_spec();
    schema_mut(&mut value)["actions"]["CopyToClipboard"]["params"]
        .as_object_mut()
        .expect("action params")
        .remove("type");
    let bad_action = validate(value).expect_err("action params schema must declare type object");
    assert_eq!(
        error_pairs(&bad_action),
        vec![(
            "invalid-schema",
            "/schema/actions/CopyToClipboard/params/type"
        )]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["functions"] = json!({
        "Fmt": {
            "params": {
                "properties": {"value": {"type": "string"}},
                "required": ["value"]
            },
            "returns": {"type": "string"}
        }
    });
    value["functions"] = json!({"Fmt": {"signature": "Fmt()"}});
    let bad_function =
        validate(value).expect_err("function params schema must declare type object");
    assert_eq!(
        error_pairs(&bad_function),
        vec![("invalid-schema", "/schema/functions/Fmt/params/type")]
    );
}

#[test]
fn validation_requires_component_property_ref_to_matching_def() {
    let mut value = valid_base_spec();
    schema_mut(&mut value)["properties"]["Button"] = json!({});
    let missing_ref = validate(value).expect_err("top-level property must reference its $def");
    assert_eq!(
        error_pairs(&missing_ref),
        vec![("invalid-schema", "/schema/properties/Button/$ref")]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["properties"]["Button"] = json!({"$ref": "#/$defs/Card"});
    let wrong_ref = validate(value).expect_err("top-level property must reference its own $def");
    assert_eq!(
        error_pairs(&wrong_ref),
        vec![("invalid-schema", "/schema/properties/Button/$ref")]
    );
}

#[test]
fn validation_rejects_refs_to_non_component_non_action_defs() {
    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Helper"] = json!({"type": "string"});
    schema_mut(&mut value)["$defs"]["Button"]["properties"]["label"] =
        json!({"$ref": "#/$defs/Helper"});
    let wrong_category =
        validate(value).expect_err("ref target must resolve as a component or action");
    assert_eq!(
        error_pairs(&wrong_category),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/label/$ref"
        )]
    );
}

#[test]
fn validation_checks_refs_and_restricted_action_sets() {
    validate(valid_base_spec()).expect("base spec must validate");

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["properties"]["label"] =
        json!({"$ref": "#/$defs/Nope"});
    let unresolved = validate(value).expect_err("unresolved ref must fail");
    assert_eq!(
        error_pairs(&unresolved),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/label/$ref"
        )]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["properties"]["label"] = json!({"$ref": "other"});
    let malformed = validate(value).expect_err("non-$defs ref must fail");
    assert_eq!(
        error_pairs(&malformed),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/label/$ref"
        )]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["properties"]["share"] = json!({
        "anyOf": [
            {"$ref": "#/$defs/CopyToClipboard"},
            {"$ref": "#/$defs/Card"}
        ]
    });
    let mixed = validate(value).expect_err("restricted action set must only name actions");
    assert_eq!(
        error_pairs(&mixed),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/share/anyOf/1"
        )]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]["Button"]["properties"]["share"] = json!({
        "anyOf": [
            {"$ref": "#/$defs/CopyToClipboard"},
            {"type": "string"}
        ]
    });
    let non_ref = validate(value).expect_err("restricted action set members must be refs");
    assert_eq!(
        error_pairs(&non_ref),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/share/anyOf/1"
        )]
    );

    let mut value = valid_base_spec();
    schema_mut(&mut value)["$defs"]
        .as_object_mut()
        .expect("$defs")
        .remove("OpenUrl");
    let missing_action_def = validate(value).expect_err("action ref target must exist in $defs");
    assert_eq!(
        error_pairs(&missing_action_def),
        vec![(
            "invalid-schema",
            "/schema/$defs/Button/properties/share/anyOf/1/$ref"
        )]
    );
}

#[test]
fn validation_checks_binding_markers_refer_to_schema_props() {
    let mut value = valid_base_spec();
    value["components"]["Button"]["signature"] =
        json!("Button(label: string, missing?: $binding<string>)");
    let unknown = validate(value).expect_err("binding marker must name a schema prop");
    assert_eq!(
        error_pairs(&unknown),
        vec![("invalid-schema", "/components/Button/signature")]
    );
    assert!(
        unknown
            .iter()
            .next()
            .expect("error")
            .message()
            .contains("missing")
    );

    let mut value = valid_base_spec();
    value["components"]["Button"]["signature"] =
        json!("Button(label: string, action?: $binding<string>)");
    let known = validate(value).expect("binding marker on a schema prop must validate");
    assert_eq!(
        known.component_signature("Button"),
        Some(
            "Button(label: string, action?: $binding<ActionExpression>, share?: @CopyToClipboard | @OpenUrl, children?: Card[])"
        )
    );

    let mut value = valid_base_spec();
    value["components"]["Button"]["signature"] = json!("Button($binding<string>)");
    let nameless = validate(value).expect_err("binding marker needs a param name");
    assert_eq!(
        error_pairs(&nameless),
        vec![("invalid-schema", "/components/Button/signature")]
    );
}

#[test]
fn validation_collects_all_errors_deterministically() {
    let mut value = valid_base_spec();
    value["components"]["Button"]["signature"] =
        json!("Button(label: string, ghost?: $binding<string>)");
    value["root"] = json!("Missing");
    value["componentGroups"] = json!([{"name": "G", "components": ["Ghost"]}]);
    schema_mut(&mut value)["$defs"]["Card"]["properties"] =
        json!({"opt": {"type": "string"}, "req": {"type": "string"}});
    schema_mut(&mut value)["$defs"]["Card"]["required"] = json!(["req"]);

    let spec = LibrarySpec::from_json_value(value).expect("shape");
    let first = spec.validate().expect_err("multiple errors");
    let second = spec.validate().expect_err("multiple errors, repeated");
    assert_eq!(first, second);
    assert_eq!(format!("{first}"), format!("{second}"));
    assert_eq!(
        error_pairs(&first),
        vec![
            ("missing-component", "/root"),
            ("missing-component", "/componentGroups/0/components/0"),
            (
                "required-after-optional",
                "/schema/$defs/Card/properties/req"
            ),
            ("invalid-schema", "/components/Button/signature"),
        ]
    );
}
