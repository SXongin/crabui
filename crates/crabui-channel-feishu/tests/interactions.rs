//! Public-API tests for Feishu interaction routing, commands, and streaming.

use crabui_channel_feishu::{
    Command, Diagnostic, DiagnosticSource, FeishuChannel, FeishuConfig, FeishuSession, HostEffect,
    Interaction, MessageRecord, Object, RequestId, ToolCatalog, ToolOutcome, Value,
};

fn channel_with_tools(tools: &[&str]) -> FeishuChannel {
    let mut config = FeishuConfig::default();
    config.tools = ToolCatalog::from_iter(tools.iter().copied());
    FeishuChannel::new(config).expect("channel constructs")
}

fn string(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn number(value: f64) -> Value {
    Value::Number(crabui_channel_feishu::Number::new(value).expect("finite"))
}

fn patch(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (key, value) in entries {
        object.insert(key, value);
    }
    object
}

fn ready_session(source: &str) -> (FeishuSession, crabui_channel_feishu::RenderResult) {
    let channel = channel_with_tools(&[]);
    channel.open_ready(&MessageRecord::new(source))
}

fn tool_calls(effects: &[HostEffect]) -> Vec<&crabui_channel_feishu::ToolRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::ToolCall(request) => Some(request),
            HostEffect::Refresh(_) => None,
        })
        .collect()
}

fn assert_runtime_error(diagnostic: &Diagnostic) {
    assert_eq!(diagnostic.source(), DiagnosticSource::Runtime);
    assert_eq!(diagnostic.code(), "runtime-error");
}

fn has_runtime_error(result: &crabui_channel_feishu::RenderResult) -> bool {
    result.diagnostics.iter().any(|diagnostic| {
        diagnostic.source() == DiagnosticSource::Runtime && diagnostic.code() == "runtime-error"
    })
}

fn refresh_schedules(effects: &[HostEffect]) -> Vec<&crabui_channel_feishu::RefreshSchedule> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            HostEffect::Refresh(schedule) => Some(schedule),
            HostEffect::ToolCall(_) => None,
        })
        .collect()
}

const STREAMING_SOURCE: &str = "$count = 0
$name = \"\"
root = Root([label, input, actions])
label = Section(\"Count: \" + $count)
input = TextInput(\"Name\", $name)
actions = Actions([go])
go = Button(\"Go\", Action([@Set($count, $count + 1)]))
items = Query(\"fetch\", {n: $count}, {n: 0})
";

#[test]
fn streaming_rejects_interactions_and_commands_without_side_effects() {
    let channel = channel_with_tools(&["fetch"]);
    let (mut session, opened) = channel.open_streaming();
    let pushed = session.push_source(STREAMING_SOURCE);
    assert_ne!(pushed.card, opened.card);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let before_forms = pushed.forms.clone();

    let rejections = [
        session.apply_interaction(Interaction {
            action_id: Some("root.children[2].items[0]".to_owned()),
            value: None,
            patch: None,
        }),
        session.apply_interaction(Interaction {
            action_id: Some("root.children[1]".to_owned()),
            value: Some(string("blocked")),
            patch: None,
        }),
        session.apply_interaction(Interaction {
            action_id: Some("root.children[2].items[0]".to_owned()),
            value: Some(string("v")),
            patch: Some(patch(vec![("name", string("n"))])),
        }),
        session.apply_action("root.children[2].items[0]"),
        session.apply_action(""),
        session.submit_form("root.children[0]", patch(vec![])),
        session.dispatch_command(Command::Refresh {
            query: "items".to_owned(),
        }),
        session.dispatch_command(Command::ResolveTool {
            request_id: RequestId::new(999),
            outcome: ToolOutcome::Success(Value::Null),
        }),
    ];
    for result in rejections {
        assert_eq!(result.card, pushed.card);
        assert_eq!(result.record, before_record);
        assert!(result.effects.is_empty());
        assert!(result.events.is_empty());
        assert_eq!(result.forms, before_forms);
        assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
        assert_runtime_error(&result.diagnostics[0]);
        assert_eq!(session.snapshot(), &before_snapshot);
        assert_eq!(session.record(), before_record);
        assert!(session.snapshot().diagnostics().is_empty());
    }

    let finished = session.finish_source();
    assert!(
        finished.diagnostics.is_empty(),
        "{:?}",
        finished.diagnostics
    );
    let calls = tool_calls(&finished.effects);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "fetch");
    assert_eq!(finished.record.source, STREAMING_SOURCE);

    let applied = session.apply_action("root.children[2].items[0]");
    assert!(applied.diagnostics.is_empty(), "{:?}", applied.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        applied.card.as_json()["body"]["elements"][0]["content"],
        "Count: 1"
    );
}

#[test]
fn apply_action_triggers_button_plan_and_rerenders() {
    let source = "$count = 0\nroot = Root([label, row])\nlabel = Section(\"Count: **\" + $count + \"**\")\nrow = Actions([inc])\ninc = Button(\"+1\", Action([@Set($count, $count + 1)]))";
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let result = session.apply_action("root.children[1].items[0]");
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert!(result.effects.is_empty());
    assert!(result.events.is_empty());
    assert_eq!(
        result.card.as_json()["body"]["elements"][0]["content"],
        "Count: **1**"
    );
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(result.record.state, session.record().state);
    assert_eq!(
        result.card.as_json()["body"]["elements"][1]["columns"][0]["elements"][0]["name"].as_str(),
        Some("root.children[1].items[0]")
    );
}

#[test]
fn apply_interaction_field_change_updates_control_value() {
    let source = "$count = 3\n$name = \"Ada\"\nroot = Root([count_input, name_input])\ncount_input = NumberInput(\"Count\", $count)\nname_input = TextInput(\"Name\", $name)";
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let changed = session.apply_interaction(Interaction {
        action_id: Some("root.children[0]".to_owned()),
        value: Some(number(5.0)),
        patch: None,
    });
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(5.0)));
    assert_eq!(
        changed.card.as_json()["body"]["elements"][0]["default_value"],
        "5"
    );

    let named = session.apply_interaction(Interaction {
        action_id: Some("root.children[1]".to_owned()),
        value: Some(string("Grace")),
        patch: None,
    });
    assert!(named.diagnostics.is_empty(), "{:?}", named.diagnostics);
    assert_eq!(
        named.card.as_json()["body"]["elements"][1]["default_value"],
        "Grace"
    );
    assert_eq!(
        session.snapshot().state().get("$name"),
        Some(&string("Grace"))
    );
}

#[test]
fn submit_form_applies_patch_and_runs_descriptor_action() {
    let source = r#"$title = ""
$points = 3
$team = "core"
$saved = "no"
frm = Form("New task", "Create", [TextInput("Title", $title), NumberInput("Points", $points), Select("team", $team, [Option("core", "Core"), Option("web", "Web")])], Action([@Set($saved, "yes")]))
status = Section("Saved: **" + $saved + "**")
root = Root([frm, status])
"#;
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let submitted = session.submit_form(
        "root.children[0]",
        patch(vec![
            ("title", string("Login bug")),
            ("points", number(5.0)),
            ("team", string("web")),
            ("unknown", string("ignored")),
        ]),
    );
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    assert_eq!(
        session.snapshot().state().get("$title"),
        Some(&string("Login bug"))
    );
    assert_eq!(
        session.snapshot().state().get("$points"),
        Some(&number(5.0))
    );
    assert_eq!(
        session.snapshot().state().get("$team"),
        Some(&string("web"))
    );
    assert_eq!(
        session.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    let form = &submitted.card.as_json()["body"]["elements"][0];
    assert_eq!(form["name"], "f_root.children[0]");
    assert_eq!(form["elements"][0]["default_value"], "Login bug");
    assert_eq!(form["elements"][1]["default_value"], "5");
    assert_eq!(form["elements"][2]["initial_option"], "Web");
    assert_eq!(
        submitted.card.as_json()["body"]["elements"][1]["content"],
        "Saved: **yes**"
    );
    assert_eq!(submitted.forms.len(), 1);
}

#[test]
fn malformed_interactions_return_unchanged_card_and_one_shot_error() {
    let source = "$count = 0\n$name = \"\"\nroot = Root([inc, input])\ninc = Button(\"Go\", Action([@Set($count, $count + 1)]))\ninput = TextInput(\"Name\", $name)";
    let (mut session, opened) = ready_session(source);
    let before_record = session.record();
    let before_state = session.snapshot().state().clone();
    let before_revision = session.snapshot().revision();
    let before_diagnostics = session.snapshot().diagnostics().to_vec();

    let cases = [
        Interaction {
            action_id: Some("root.children[0]".to_owned()),
            value: Some(string("v")),
            patch: Some(patch(vec![("count", number(1.0))])),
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
            action_id: Some("root.children[99]".to_owned()),
            value: None,
            patch: Some(patch(vec![("count", number(1.0))])),
        },
    ];
    for interaction in cases {
        let result = session.apply_interaction(interaction);
        assert_eq!(result.card, opened.card);
        assert_eq!(result.record, before_record);
        assert!(result.effects.is_empty());
        assert!(result.events.is_empty());
        assert!(has_runtime_error(&result), "{:?}", result.diagnostics);
        assert_eq!(session.record(), before_record);
        assert_eq!(session.snapshot().state(), &before_state);
        assert_eq!(session.snapshot().revision(), before_revision);
        assert_eq!(session.snapshot().diagnostics(), &before_diagnostics);
    }

    let unknown_action = session.apply_action("root.children[99]");
    assert_eq!(unknown_action.card, opened.card);
    assert_eq!(unknown_action.record, before_record);
    assert!(unknown_action.effects.is_empty());
    assert!(has_runtime_error(&unknown_action));
    assert_eq!(session.record(), before_record);
    assert_eq!(
        session.snapshot().diagnostics(),
        before_diagnostics.as_slice()
    );

    let missing_field_value = session.apply_interaction(Interaction {
        action_id: Some("root.children[1]".to_owned()),
        value: None,
        patch: None,
    });
    assert_eq!(missing_field_value.record, before_record);
    assert!(has_runtime_error(&missing_field_value));

    let clean = session.apply_action("root.children[0]");
    assert!(clean.diagnostics.is_empty(), "{:?}", clean.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
}

#[test]
fn missing_field_value_interaction_is_a_malformed_one_shot_noop() {
    let source = "$count = 0\n$name = \"\"\nroot = Root([input, actions, status])\ninput = TextInput(\"Name\", $name)\nactions = Actions([inc])\ninc = Button(\"+1\", Action([@Set($count, $count + 1)]))\nstatus = Section(\"Count: \" + $count)";
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();

    let result = session.apply_interaction(Interaction {
        action_id: Some("root.children[0]".to_owned()),
        value: None,
        patch: None,
    });

    assert_eq!(result.card, opened.card);
    assert_eq!(result.record, before_record);
    assert!(result.effects.is_empty());
    assert!(result.events.is_empty());
    assert_eq!(result.diagnostics.len(), 1, "{:?}", result.diagnostics);
    assert_runtime_error(&result.diagnostics[0]);
    assert_eq!(result.diagnostics[0].path(), Some("root.children[0]"));
    assert!(
        result.diagnostics[0].message().contains("requires a value"),
        "{:?}",
        result.diagnostics[0]
    );
    assert_eq!(session.snapshot(), &before_snapshot);
    assert_eq!(session.record(), before_record);

    let cleaned = session.apply_action("root.children[1].items[0]");
    assert!(cleaned.diagnostics.is_empty(), "{:?}", cleaned.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
}

#[test]
fn dispatch_command_resolves_queries_and_refreshes() {
    let channel = channel_with_tools(&["fetch"]);
    let source = "$count = 1\nroot = Root([label])\nlabel = Section(\"Count: \" + items.n)\nitems = Query(\"fetch\", {n: $count}, {n: 0})";
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    let requests = tool_calls(&opened.effects);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tool(), "fetch");
    let request_id = requests[0].request_id();

    let resolved = session.dispatch_command(Command::ResolveTool {
        request_id,
        outcome: ToolOutcome::Success(Value::Object(patch(vec![("n", number(7.0))]))),
    });
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert_eq!(
        resolved.card.as_json()["body"]["elements"][0]["content"],
        "Count: 7"
    );
    assert_eq!(resolved.record, session.record());

    let refreshed = session.dispatch_command(Command::Refresh {
        query: "items".to_owned(),
    });
    let calls = tool_calls(&refreshed.effects);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "fetch");
    assert_eq!(calls[0].arguments().get("n"), Some(&number(1.0)));
    assert_ne!(calls[0].request_id(), RequestId::new(0));
    assert!(
        refreshed.diagnostics.is_empty(),
        "{:?}",
        refreshed.diagnostics
    );
}

#[test]
fn replace_source_preserves_state_and_form_values_and_reopen_reissues_queries() {
    let channel = channel_with_tools(&["fetch"]);
    let first = r#"$count = 1
$name = "Ada"
root = Root([input, frm])
input = NumberInput("Count", $count)
frm = Form("Task", "Save", [TextInput("Name", $name)])
"#;
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(first));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);

    let changed = session.apply_interaction(Interaction {
        action_id: Some("root.children[0]".to_owned()),
        value: Some(number(4.0)),
        patch: None,
    });
    assert!(changed.diagnostics.is_empty(), "{:?}", changed.diagnostics);
    let submitted = session.submit_form("root.children[1]", patch(vec![("name", string("Grace"))]));
    assert!(
        submitted.diagnostics.is_empty(),
        "{:?}",
        submitted.diagnostics
    );
    let saved = session.record();
    assert_eq!(saved.source, first);

    let replaced = session.replace_source(
        r#"$count = 1
$name = "other"
root = Root([input, frm])
input = NumberInput("Count", $count)
frm = Form("Task", "Save", [TextInput("Name", $name)])
"#,
    );
    assert!(
        replaced.diagnostics.is_empty(),
        "{:?}",
        replaced.diagnostics
    );
    assert_eq!(
        replaced.card.as_json()["body"]["elements"][0]["default_value"],
        "4"
    );
    assert_eq!(
        replaced.card.as_json()["body"]["elements"][1]["elements"][0]["default_value"],
        "Grace"
    );
    assert_eq!(replaced.record.state, saved.state);

    let with_query = r#"$count = 1
$name = "Ada"
root = Root([input, frm, label])
input = NumberInput("Count", $count)
frm = Form("Task", "Save", [TextInput("Name", $name)])
label = Section("Count: " + items.n + " · " + $name)
items = Query("fetch", {n: $count, name: $name}, {n: 0})
"#;
    let reopened_record = MessageRecord {
        source: with_query.to_owned(),
        state: replaced.record.state.clone(),
    };
    let (mut reopened, result) = channel.open_ready(&reopened_record);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let calls = tool_calls(&result.effects);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments().get("n"), Some(&number(4.0)));
    assert_eq!(calls[0].arguments().get("name"), Some(&string("Grace")));
    assert_eq!(
        result.card.as_json()["body"]["elements"][0]["default_value"],
        "4"
    );
    assert_eq!(
        result.card.as_json()["body"]["elements"][1]["elements"][0]["default_value"],
        "Grace"
    );
    assert_eq!(reopened.record().state, replaced.record.state);
    let resolved = reopened.dispatch_command(Command::ResolveTool {
        request_id: calls[0].request_id(),
        outcome: ToolOutcome::Success(Value::Object(patch(vec![("n", number(9.0))]))),
    });
    assert_eq!(
        resolved.card.as_json()["body"]["elements"][2]["content"],
        "Count: 9 · Grace"
    );
}

#[test]
fn apply_action_and_submit_form_are_thin_sugar_over_apply_interaction() {
    let channel = channel_with_tools(&[]);
    let source = r#"$count = 0
$name = ""
$saved = "no"
root = Root([frm, actions, status])
frm = Form("Task", "Save", [TextInput("Name", $name)], Action([@Set($saved, "yes")]))
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
status = Section("Count: " + $count + " · Saved: " + $saved)
"#;
    let (mut direct_action, _) = channel.open_ready(&MessageRecord::new(source));
    let (mut sugar_action, _) = channel.open_ready(&MessageRecord::new(source));

    let from_sugar = sugar_action.apply_action("root.children[1].items[0]");
    let from_primitive = direct_action.apply_interaction(Interaction {
        action_id: Some("root.children[1].items[0]".to_owned()),
        value: None,
        patch: None,
    });
    assert_eq!(from_sugar, from_primitive);
    assert_eq!(sugar_action.snapshot(), direct_action.snapshot());
    assert_eq!(
        from_sugar.card.as_json()["body"]["elements"][2]["content"],
        "Count: 1 · Saved: no"
    );

    let form_patch = patch(vec![
        ("name", string("Ada")),
        ("unknown", string("ignored")),
        ("$name", string("not-a-field-name")),
    ]);
    let from_form_sugar = sugar_action.submit_form("root.children[0]", form_patch.clone());
    let from_form_primitive = direct_action.apply_interaction(Interaction {
        action_id: Some("root.children[0]".to_owned()),
        value: None,
        patch: Some(form_patch),
    });
    assert_eq!(from_form_sugar, from_form_primitive);
    assert_eq!(sugar_action.snapshot(), direct_action.snapshot());
    assert_eq!(
        sugar_action.snapshot().state().get("$name"),
        Some(&string("Ada"))
    );
    assert_eq!(
        sugar_action.snapshot().state().get("$saved"),
        Some(&string("yes"))
    );
    assert_eq!(
        from_form_sugar.card.as_json()["body"]["elements"][2]["content"],
        "Count: 1 · Saved: yes"
    );
}

#[test]
fn malformed_interactions_leave_session_unchanged_and_are_one_shot() {
    let source = r#"$count = 0
$name = ""
root = Root([label, input, actions, status])
label = Section("Count: " + $count)
input = TextInput("Name", $name)
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
status = Section(123)
"#;
    let (mut session, opened) = ready_session(source);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let before_diagnostics = session.snapshot().diagnostics().to_vec();
    assert_eq!(opened.diagnostics, before_diagnostics);
    assert!(!before_diagnostics.is_empty());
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
            action_id: None,
            value: Some(string("v")),
            patch: None,
        },
        Interaction {
            action_id: None,
            value: None,
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: Some(String::new()),
            value: None,
            patch: None,
        },
        Interaction {
            action_id: Some(String::new()),
            value: Some(string("v")),
            patch: None,
        },
        Interaction {
            action_id: Some(String::new()),
            value: None,
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: Some("root.children[99]".to_owned()),
            value: None,
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: Some("root.children[1]".to_owned()),
            value: None,
            patch: Some(patch(vec![("name", string("n"))])),
        },
        Interaction {
            action_id: Some("root.children[1]".to_owned()),
            value: None,
            patch: None,
        },
    ];

    for interaction in malformed {
        let result = session.apply_interaction(interaction);
        assert_eq!(result.card, opened.card);
        assert_eq!(result.record, before_record);
        assert_eq!(result.record.state, before_record.state);
        assert!(result.effects.is_empty());
        assert!(result.events.is_empty());
        assert_eq!(result.forms, before_forms);
        assert_eq!(
            result.diagnostics.len(),
            before_diagnostics.len() + 1,
            "{:?}",
            result.diagnostics
        );
        assert_eq!(
            &result.diagnostics[..before_diagnostics.len()],
            before_diagnostics.as_slice()
        );
        assert_runtime_error(result.diagnostics.last().expect("one-shot error"));
        assert_eq!(session.snapshot(), &before_snapshot);
        assert_eq!(session.record(), before_record);
        assert_eq!(session.snapshot().revision(), before_snapshot.revision());
        assert_eq!(
            session.snapshot().diagnostics(),
            before_diagnostics.as_slice()
        );
    }

    let cleaned = session.apply_action("root.children[2].items[0]");
    assert!(
        cleaned
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code() != "runtime-error"),
        "one-shot malformed diagnostics must not persist: {:?}",
        cleaned.diagnostics
    );
    assert_eq!(
        cleaned.diagnostics, before_diagnostics,
        "only persistent snapshot diagnostics remain"
    );
    assert_eq!(
        session.snapshot().revision(),
        before_snapshot.revision() + 1
    );
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
    assert_eq!(
        cleaned.card.as_json()["body"]["elements"][0]["content"],
        "Count: 1"
    );
    assert_eq!(cleaned.record, session.record());
}

#[test]
fn parseable_unknown_targets_delegate_to_core_diagnostic_noops() {
    let source = r#"$count = 0
$name = ""
root = Root([label, input, actions])
label = Section("Count: " + $count)
input = TextInput("Name", $name)
actions = Actions([inc])
inc = Button("+1", Action([@Set($count, $count + 1)]))
"#;
    let (mut session, opened) = ready_session(source);
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let before_forms = opened.forms.clone();

    let cases: [(&str, bool, &str); 4] = [
        ("missing.action", false, "unknown action instance"),
        ("root.children[0]", false, "has no trigger action"),
        ("missing.field", true, "unknown field instance"),
        ("root.children[0]", true, "is not a field component"),
    ];

    for (path, field_change, message_fragment) in cases {
        let result = if field_change {
            session.apply_interaction(Interaction {
                action_id: Some(path.to_owned()),
                value: Some(string("value")),
                patch: None,
            })
        } else {
            session.apply_action(path)
        };
        assert_eq!(result.card, opened.card, "{path}");
        assert_eq!(result.record, before_record, "{path}");
        assert!(result.effects.is_empty(), "{path}");
        assert!(result.events.is_empty(), "{path}");
        assert_eq!(result.forms, before_forms, "{path}");
        assert_eq!(
            result.diagnostics.len(),
            1,
            "{path}: {:?}",
            result.diagnostics
        );
        assert_runtime_error(&result.diagnostics[0]);
        assert_eq!(result.diagnostics[0].path(), Some(path), "{path}");
        assert!(
            result.diagnostics[0].message().contains(message_fragment),
            "{path}: {:?}",
            result.diagnostics[0]
        );
        assert_eq!(session.snapshot(), &before_snapshot, "{path}");
        assert_eq!(session.record(), before_record, "{path}");
    }

    let cleaned = session.apply_action("root.children[2].items[0]");
    assert!(cleaned.diagnostics.is_empty(), "{:?}", cleaned.diagnostics);
    assert_eq!(session.snapshot().state().get("$count"), Some(&number(1.0)));
}

#[test]
fn dispatch_command_resolves_query_updates_forms_and_refresh_schedule() {
    let channel = channel_with_tools(&["fetch"]);
    let source = r#"$count = 1
$name = "Ada"
root = Root([frm, status])
frm = Form(items.name, "Save", [TextInput("Name", $name)], Action([@Set($name, $name)]))
status = Section("Count: " + items.n)
items = Query("fetch", {n: $count}, {name: "draftForm", n: 0}, 5)
"#;
    let (mut session, opened) = channel.open_ready(&MessageRecord::new(source));
    assert!(opened.diagnostics.is_empty(), "{:?}", opened.diagnostics);
    assert_eq!(opened.record, session.record());
    assert_eq!(opened.record.source, source);
    assert_eq!(opened.forms.len(), 1);
    assert_eq!(opened.forms[0].name(), "draftForm");

    let calls = tool_calls(&opened.effects);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "fetch");
    assert_eq!(calls[0].arguments().get("n"), Some(&number(1.0)));
    let first_request = calls[0].request_id();
    let schedules = refresh_schedules(&opened.effects);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].query(), "items");
    assert_eq!(schedules[0].generation(), 1);
    assert_eq!(schedules[0].interval_seconds(), 5.0);
    assert_eq!(
        opened.card.as_json()["body"]["elements"][1]["content"],
        "Count: 0"
    );

    let resolved = session.dispatch_command(Command::ResolveTool {
        request_id: first_request,
        outcome: ToolOutcome::Success(Value::Object(patch(vec![
            ("name", string("resolvedForm")),
            ("n", number(7.0)),
        ]))),
    });
    assert!(
        resolved.diagnostics.is_empty(),
        "{:?}",
        resolved.diagnostics
    );
    assert!(resolved.effects.is_empty(), "{:?}", resolved.effects);
    assert!(resolved.events.is_empty());
    assert_eq!(resolved.record, session.record());
    assert_eq!(resolved.forms, session.snapshot().forms());
    assert_eq!(resolved.forms.len(), 1);
    assert_eq!(resolved.forms[0].name(), "resolvedForm");
    assert_eq!(
        resolved.card.as_json()["body"]["elements"][1]["content"],
        "Count: 7"
    );

    let refreshed = session.dispatch_command(Command::Refresh {
        query: "items".to_owned(),
    });
    assert!(
        refreshed.diagnostics.is_empty(),
        "{:?}",
        refreshed.diagnostics
    );
    assert!(refreshed.events.is_empty());
    assert_eq!(refreshed.record, session.record());
    assert_eq!(refreshed.forms, session.snapshot().forms());
    let calls = tool_calls(&refreshed.effects);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].tool(), "fetch");
    assert_eq!(calls[0].arguments().get("n"), Some(&number(1.0)));
    assert_ne!(calls[0].request_id(), first_request);
    let refresh_request = calls[0].request_id();
    let schedules = refresh_schedules(&refreshed.effects);
    assert_eq!(schedules.len(), 1);
    assert_eq!(schedules[0].query(), "items");
    assert_eq!(schedules[0].generation(), 2);
    assert_eq!(schedules[0].interval_seconds(), 5.0);
    assert_eq!(
        refreshed.card.as_json()["body"]["elements"][1]["content"],
        "Count: 7"
    );

    let refreshed_result = session.dispatch_command(Command::ResolveTool {
        request_id: refresh_request,
        outcome: ToolOutcome::Success(Value::Object(patch(vec![
            ("name", string("refreshedForm")),
            ("n", number(9.0)),
        ]))),
    });
    assert!(
        refreshed_result.diagnostics.is_empty(),
        "{:?}",
        refreshed_result.diagnostics
    );
    assert_eq!(refreshed_result.record, session.record());
    assert_eq!(refreshed_result.forms.len(), 1);
    assert_eq!(refreshed_result.forms[0].name(), "refreshedForm");
    assert_eq!(
        refreshed_result.card.as_json()["body"]["elements"][1]["content"],
        "Count: 9"
    );

    let before_snapshot = session.snapshot().clone();
    let before_record = session.record();
    let before_card = refreshed_result.card.clone();
    for command in [
        Command::Refresh {
            query: "missing".to_owned(),
        },
        Command::ResolveTool {
            request_id: RequestId::new(999),
            outcome: ToolOutcome::Success(Value::Null),
        },
    ] {
        let rejected = session.dispatch_command(command);
        assert_eq!(rejected.card, before_card);
        assert_eq!(rejected.record, before_record);
        assert!(rejected.effects.is_empty());
        assert!(rejected.events.is_empty());
        assert_eq!(rejected.diagnostics.len(), 1, "{:?}", rejected.diagnostics);
        assert_runtime_error(&rejected.diagnostics[0]);
        assert_eq!(session.snapshot(), &before_snapshot);
        assert_eq!(session.record(), before_record);
    }
}
