//! Prompt text rendering.

use serde_json::{Map, Value};

use super::options::{PromptOptions, ToolDescriptor};
use crate::library::ValidatedLibrary;

const DEFAULT_PREAMBLE: &str = "You are an assistant that replies using openui-lang, a declarative UI \
language for generative interfaces. Respond with a single openui-lang program only: no markdown \
fences and no prose before or after it.";

const DEFAULT_INLINE_PREAMBLE: &str = "You are an assistant that replies using openui-lang, a \
declarative UI language for generative interfaces. Follow the rules below when you write a \
program or answer a question.";

/// Generates the deterministic OpenUI 1.0 system prompt for a validated
/// library and prompt options.
pub fn generate_system_prompt(library: &ValidatedLibrary, options: &PromptOptions) -> String {
    let effective_tool_calls = options.tool_calls.unwrap_or(!options.tools.is_empty());
    let effective_bindings = options.bindings.unwrap_or(effective_tool_calls);
    let show_builtins = effective_tool_calls || effective_bindings || options.builtin_functions;

    let mut parts: Vec<String> = Vec::new();

    let default_preamble = if options.inline_mode {
        DEFAULT_INLINE_PREAMBLE
    } else {
        DEFAULT_PREAMBLE
    };
    let preamble = options.preamble.as_deref().unwrap_or(default_preamble);
    if !preamble.is_empty() {
        parts.push(preamble.to_owned());
    }

    parts.push(syntax_section(library, effective_bindings));
    parts.push(component_section(library, effective_bindings));

    let show_functions = show_builtins || !library.functions().is_empty();
    if show_functions {
        parts.push(functions_section(
            library,
            show_builtins,
            effective_bindings,
        ));
    }

    if effective_tool_calls {
        parts.push(queries_section(
            effective_bindings,
            !options.tools.is_empty(),
        ));
        if !options.tools.is_empty() {
            parts.push(tools_section(&options.tools));
        }
    }

    if has_action_surface(library) || effective_tool_calls || effective_bindings {
        parts.push(action_section(
            library,
            effective_tool_calls,
            effective_bindings,
        ));
    }

    parts.push(streaming_section(
        library,
        effective_tool_calls,
        effective_bindings,
    ));

    if let Some(examples) = examples_section(options) {
        parts.push(examples);
    }

    if options.edit_mode {
        parts.push(edit_mode_section());
    }

    if options.inline_mode {
        parts.push(inline_mode_section());
    }

    if !options.additional_rules.is_empty() {
        parts.push(additional_rules_section(&options.additional_rules));
    }

    parts.join("\n\n")
}

fn syntax_section(library: &ValidatedLibrary, bindings: bool) -> String {
    let entry = match library.root() {
        Some(root) => format!("`root = {root}(...)`"),
        None => "`root = ...` using the root component".to_owned(),
    };
    let mut lines = vec![
        "## Syntax Rules".to_owned(),
        String::new(),
        "1. Write one statement per line as `name = Expression`.".to_owned(),
        format!("2. `root` is the entry statement: define {entry}."),
        "3. Call arguments are positional: pass values in the order shown in the signatures. Never use named `key: value` arguments in a call.".to_owned(),
        "4. Omit optional arguments from the end; do not pass placeholders.".to_owned(),
        "5. Expressions support strings, numbers, booleans, null, arrays, objects, identifiers, member access, indexing, arithmetic, comparison, logical operators, and `condition ? then : else`.".to_owned(),
        "6. Strings use double quotes with backslash escapes.".to_owned(),
        "7. Every defined statement must be reachable from `root`; unreferenced statements are discarded.".to_owned(),
    ];
    if bindings {
        lines.push("8. `$name = default` declares a state variable; props typed `$binding<type>` accept a `$name` reference. Using an undeclared `$name` creates it with a null default.".to_owned());
    }
    lines.join("\n")
}

fn format_entry(signature: &str, description: Option<&str>) -> String {
    match description.map(single_line) {
        Some(description) if !description.is_empty() => format!("{signature} — {description}"),
        _ => signature.to_owned(),
    }
}

fn single_line(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            if !output.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                output.push(' ');
                pending_space = false;
            }
            output.push(character);
        }
    }
    output
}

fn entry_signature<'a, I>(
    stored_signature: &str,
    name: &str,
    props: I,
    returns: Option<&str>,
    bindings: bool,
) -> String
where
    I: Iterator<Item = (&'a str, bool, &'a str, bool)>,
{
    if bindings {
        return stored_signature.to_owned();
    }
    let params = props
        .map(|(prop_name, required, type_str, bound)| {
            let rendered_type = if bound {
                type_str
                    .strip_prefix("$binding<")
                    .and_then(|inner| inner.strip_suffix('>'))
                    .unwrap_or(type_str)
            } else {
                type_str
            };
            format!(
                "{prop_name}{}: {rendered_type}",
                if required { "" } else { "?" }
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    match returns {
        Some(returns) => format!("{name}({params}) → {returns}"),
        None => format!("{name}({params})"),
    }
}

fn component_section(library: &ValidatedLibrary, bindings: bool) -> String {
    let mut lines = vec![
        "## Component Signatures".to_owned(),
        String::new(),
        "Arguments marked with `?` are optional. Prefer named references for sub-components over deep inline calls.".to_owned(),
    ];
    if bindings {
        lines.push(
            "Props typed `$binding<type>` accept a `$name` state variable for two-way binding."
                .to_owned(),
        );
    }
    if has_action_expression(library) {
        lines.push(
            "Props typed `ActionExpression` accept any action step; see the Actions section."
                .to_owned(),
        );
    }
    if has_restricted_action_slot(library) {
        lines.push(
            "Action props written as `@Name | @Name` accept only the listed actions.".to_owned(),
        );
    }

    let groups = library.component_groups();
    if groups.is_empty() {
        lines.push(String::new());
        for component in library.components() {
            let signature = entry_signature(
                &component.signature,
                &component.name,
                component.props.iter().map(|prop| {
                    (
                        prop.name.as_str(),
                        prop.required,
                        prop.type_str.as_str(),
                        prop.binding,
                    )
                }),
                None,
                bindings,
            );
            lines.push(format_entry(&signature, component.description.as_deref()));
        }
        return lines.join("\n");
    }

    let assignments: Vec<Option<usize>> = library
        .components()
        .iter()
        .map(|component| {
            groups
                .iter()
                .position(|group| group.components.iter().any(|name| name == &component.name))
        })
        .collect();

    for (group_index, group) in groups.iter().enumerate() {
        lines.push(String::new());
        lines.push(format!("### {}", group.name));
        for (component, assignment) in library.components().iter().zip(&assignments) {
            if *assignment == Some(group_index) {
                let signature = entry_signature(
                    &component.signature,
                    &component.name,
                    component.props.iter().map(|prop| {
                        (
                            prop.name.as_str(),
                            prop.required,
                            prop.type_str.as_str(),
                            prop.binding,
                        )
                    }),
                    None,
                    bindings,
                );
                lines.push(format_entry(&signature, component.description.as_deref()));
            }
        }
        if let Some(notes) = &group.notes {
            for note in notes {
                lines.push(note.clone());
            }
        }
    }

    let ungrouped = assignments.iter().any(Option::is_none);
    if ungrouped {
        lines.push(String::new());
        lines.push("### Other".to_owned());
        for (component, assignment) in library.components().iter().zip(&assignments) {
            if assignment.is_none() {
                let signature = entry_signature(
                    &component.signature,
                    &component.name,
                    component.props.iter().map(|prop| {
                        (
                            prop.name.as_str(),
                            prop.required,
                            prop.type_str.as_str(),
                            prop.binding,
                        )
                    }),
                    None,
                    bindings,
                );
                lines.push(format_entry(&signature, component.description.as_deref()));
            }
        }
    }
    lines.join("\n")
}

fn functions_section(library: &ValidatedLibrary, show_builtins: bool, bindings: bool) -> String {
    let mut lines = Vec::new();
    if show_builtins {
        lines.push("## Built-in Functions".to_owned());
        lines.push(String::new());
        lines.push("Built-in functions use the `@` prefix. Call them with positional arguments and do not invent other built-in functions.".to_owned());
        lines.push(String::new());
        lines.extend(
            [
                "@Count(array: any[]) → number — Number of elements in the array",
                "@First(array: any[]) → any — First element of the array, or null when empty",
                "@Last(array: any[]) → any — Last element of the array, or null when empty",
                "@Sum(array: any[]) → number — Sum of the numeric values in the array",
                "@Avg(array: any[]) → number — Average of the numeric values in the array",
                "@Min(array: any[]) → number — Smallest numeric value in the array",
                "@Max(array: any[]) → number — Largest numeric value in the array",
                "@Filter(array: any[], field: string, operator: \"==\" | \"!=\" | \">\" | \"<\" | \">=\" | \"<=\" | \"contains\", value: any) → any[] — Keeps elements whose field matches the operator and value",
                "@Sort(array: any[], field: string, direction?: \"asc\" | \"desc\") → any[] — Stable sort by field, ascending unless direction is \"desc\"",
                "@Round(number: number, decimals?: number) → number — Rounds a number to the given number of decimals, default 0",
                "@Abs(number: number) → number — Absolute value of a number",
                "@Floor(number: number) → number — Rounds a number down to an integer",
                "@Ceil(number: number) → number — Rounds a number up to an integer",
                "@Each(array: any[], varName: string, template: any) → any[] — Evaluates a template for every element; varName is bound only inside the inline template",
            ]
            .into_iter()
            .map(str::to_owned),
        );
    }

    if !library.functions().is_empty() {
        if show_builtins {
            lines.push(String::new());
            lines.push("### Custom Functions".to_owned());
            lines.push(String::new());
            lines.push("Custom functions are pure, synchronous, and called with the `@` prefix like built-ins.".to_owned());
        } else {
            lines.push("## Custom Functions".to_owned());
            lines.push(String::new());
            lines.push(
                "Custom functions are pure, synchronous, and called with the `@` prefix."
                    .to_owned(),
            );
        }
        lines.push(String::new());
        for function in library.functions() {
            let signature = entry_signature(
                &function.signature,
                &function.name,
                function.params.iter().map(|param| {
                    (
                        param.name.as_str(),
                        param.required,
                        param.type_str.as_str(),
                        param.binding,
                    )
                }),
                Some(function.returns_type.as_str()),
                bindings,
            );
            lines.push(format_entry(
                &format!("@{signature}"),
                function.description.as_deref(),
            ));
        }
    }
    lines.join("\n")
}

fn queries_section(bindings: bool, has_tools: bool) -> String {
    let mut lines = vec![
        "## Queries and Mutations".to_owned(),
        String::new(),
        "Use `Query(\"tool_name\", { args }, defaults, refreshSeconds?)` to read live data: the defaults render immediately and the tool result replaces them when it arrives. Query results use plain identifiers.".to_owned(),
        "Use `Mutation(\"tool_name\", { args })` to write data: a mutation runs only when an action calls `@Run(mutationRef)`, never on load. Mutation results use plain identifiers.".to_owned(),
    ];
    if bindings {
        lines.push(
            "Query and Mutation argument objects may reference `$name` state variables; a query re-fetches when one of those variables changes.".to_owned(),
        );
    }
    if has_tools {
        lines.push(
            "Use only the tool names listed in the tools section; never invent a tool name. Use Query for reads and Mutation for writes instead of hardcoding tool results."
                .to_owned(),
        );
    } else {
        lines.push(
            "Never invent a tool name. Use Query for reads and Mutation for writes instead of hardcoding tool results."
                .to_owned(),
        );
    }
    lines.join("\n")
}

fn tools_section(tools: &[ToolDescriptor]) -> String {
    let mut lines = vec![
        "## Available Tools".to_owned(),
        String::new(),
        "Use these tool names in Query and Mutation calls:".to_owned(),
    ];
    for tool in tools {
        if tool.input_schema.is_none() && tool.output_schema.is_none() {
            lines.push(format!("- {}", tool.name));
        } else {
            lines.push(format!("- {}", tool_signature(tool)));
        }
        if let Some(description) = &tool.description {
            if !description.is_empty() {
                lines.push(format!("  {description}"));
            }
        }
        if let Some(annotations) = &tool.annotations {
            let rendered = serde_json::to_string(annotations).unwrap_or_else(|_| "null".to_owned());
            lines.push(format!("  Annotations: {rendered}"));
        }
    }
    lines.join("\n")
}

fn tool_signature(tool: &ToolDescriptor) -> String {
    let mut arguments = Vec::new();
    if let Some(schema) = &tool.input_schema {
        if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
            let required = required_names(schema.get("required"));
            for (name, property_schema) in properties {
                let marker = if required.contains(&name.as_str()) {
                    ""
                } else {
                    "?"
                };
                arguments.push(format!("{name}{marker}: {}", schema_type(property_schema)));
            }
        }
    }
    let mut signature = format!("{}({})", tool.name, arguments.join(", "));
    if let Some(output_schema) = &tool.output_schema {
        signature.push_str(" → ");
        signature.push_str(&schema_type(output_schema));
    }
    signature
}

fn required_names(value: Option<&Value>) -> Vec<&str> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn schema_type(schema: &Value) -> String {
    let Some(object) = schema.as_object() else {
        return "any".to_owned();
    };
    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        return reference
            .strip_prefix("#/$defs/")
            .unwrap_or(reference)
            .to_owned();
    }
    if let Some(Value::Array(values)) = object.get("enum") {
        if !values.is_empty() {
            return values
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join(" | ");
        }
    }
    if let Some(value) = object.get("const") {
        return value.to_string();
    }
    for keyword in ["anyOf", "oneOf"] {
        if let Some(Value::Array(options)) = object.get(keyword) {
            if !options.is_empty() {
                return options
                    .iter()
                    .map(schema_type)
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
        }
    }
    match object.get("type") {
        Some(Value::String(type_name)) => schema_type_name(type_name, object),
        Some(Value::Array(types)) => {
            let rendered: Vec<String> = types
                .iter()
                .filter_map(Value::as_str)
                .map(|type_name| schema_type_name(type_name, object))
                .collect();
            if rendered.is_empty() {
                "any".to_owned()
            } else {
                rendered.join(" | ")
            }
        }
        _ if object.get("properties").is_some_and(Value::is_object) => object_type(object),
        _ => "any".to_owned(),
    }
}

fn schema_type_name(type_name: &str, object: &Map<String, Value>) -> String {
    match type_name {
        "string" => "string".to_owned(),
        "number" | "integer" => "number".to_owned(),
        "boolean" => "boolean".to_owned(),
        "array" => match object.get("items") {
            Some(items) if items.is_object() => {
                let inner = schema_type(items);
                if is_union(items) {
                    format!("({inner})[]")
                } else {
                    format!("{inner}[]")
                }
            }
            Some(items) if items.is_array() => "any[]".to_owned(),
            _ => "any[]".to_owned(),
        },
        "object" => object_type(object),
        "null" => "null".to_owned(),
        _ => "any".to_owned(),
    }
}

fn object_type(object: &Map<String, Value>) -> String {
    let Some(properties) = object.get("properties").and_then(Value::as_object) else {
        return "object".to_owned();
    };
    if properties.is_empty() {
        return "object".to_owned();
    }
    let required = required_names(object.get("required"));
    let fields: Vec<String> = properties
        .iter()
        .map(|(name, schema)| {
            let marker = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            format!("{name}{marker}: {}", schema_type(schema))
        })
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn is_union(schema: &Value) -> bool {
    let Some(object) = schema.as_object() else {
        return false;
    };
    for keyword in ["anyOf", "oneOf"] {
        if object
            .get(keyword)
            .and_then(Value::as_array)
            .is_some_and(|options| options.len() > 1)
        {
            return true;
        }
    }
    if object
        .get("type")
        .and_then(Value::as_array)
        .is_some_and(|types| types.len() > 1)
    {
        return true;
    }
    object
        .get("enum")
        .and_then(Value::as_array)
        .is_some_and(|values| values.len() > 1)
}

fn action_section(library: &ValidatedLibrary, tool_calls: bool, bindings: bool) -> String {
    let mut lines = vec![
        "## Actions".to_owned(),
        String::new(),
        "An action prop accepts a single action directly without a wrapper, or several actions inside `Action([...])`. A plain array of actions is data, not an `Action`. Actions run in order.".to_owned(),
    ];
    if has_restricted_action_slot(library) {
        lines.push(
            "A restricted slot printed as `@Name | @Name` accepts only the actions listed there."
                .to_owned(),
        );
    }
    lines.push(String::new());
    lines.push("Write action steps with the `@` prefix. Available steps:".to_owned());
    if tool_calls {
        lines
            .push("@Run(ref: Query | Mutation) — Runs a mutation or re-fetches a query".to_owned());
    }
    lines.push(
        "@ToAssistant(message: string, context?: any) — Sends a message and optional context to the assistant".to_owned(),
    );
    lines.push("@OpenUrl(url: string) — Opens a URL".to_owned());
    if bindings {
        lines.push("@Set(variable: any, value: any) — Sets a state variable to a value".to_owned());
        lines.push(
            "@Reset(variable: any) — Restores state variables to their declared defaults"
                .to_owned(),
        );
    }
    for action in library.actions() {
        let signature = entry_signature(
            &action.signature,
            &action.name,
            action.params.iter().map(|param| {
                (
                    param.name.as_str(),
                    param.required,
                    param.type_str.as_str(),
                    param.binding,
                )
            }),
            None,
            bindings,
        );
        lines.push(format_entry(
            &format!("@{signature}"),
            action.description.as_deref(),
        ));
    }
    lines.join("\n")
}

fn streaming_section(library: &ValidatedLibrary, tool_calls: bool, bindings: bool) -> String {
    let root_step = match library.root() {
        Some(root) => {
            format!("`root = {root}(...)` first so the outer frame appears immediately")
        }
        None => "`root = ...` first so the outer frame appears immediately".to_owned(),
    };
    let mut steps = vec![root_step];
    if bindings {
        steps.push("state declarations (`$name = default`) next".to_owned());
    }
    if tool_calls {
        steps.push("queries with their default values next".to_owned());
    }
    steps.push("component definitions after the frame".to_owned());
    steps.push("leaf text and data values last".to_owned());

    let numbered: Vec<String> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| format!("{}. {step}", index + 1))
        .collect();
    format!(
        "## Hoisting and Streaming\n\nReferences may be hoisted: a statement can use a name defined on a later line, because all references resolve after the full source is parsed. While a response streams, the parser re-reads the accumulated text on every chunk, so references fill in as their definitions arrive.\n\nRecommended order:\n{}",
        numbered.join("\n")
    )
}

fn examples_section(options: &PromptOptions) -> Option<String> {
    if options.examples.is_empty() && options.tool_examples.is_empty() {
        return None;
    }
    let mut lines = vec!["## Examples".to_owned()];
    for example in options.examples.iter().chain(&options.tool_examples) {
        lines.push(String::new());
        lines.push(example.clone());
    }
    Some(lines.join("\n"))
}

fn edit_mode_section() -> String {
    "## Edit Mode\n\nEdit mode sends the current program with the request. Reply with only the changed or new statements; the host merges them into the current program by statement name after streaming finishes. A reused statement name replaces that statement, and a new name appends one. Unchanged statements stay in place automatically.\n\n- Reuse existing statement names exactly; do not rename statements.\n- Do not repeat unchanged statements or send the complete program.\n- To delete a component, re-declare its parent without that component in its children or items; statements that become unreachable are removed.\n- Keep patches small and focused on the request.".to_owned()
}

fn inline_mode_section() -> String {
    "## Inline Mode\n\nIn inline mode, put openui-lang code inside fenced code blocks tagged `openui-lang`, with any explanatory prose outside the fences. For example:\n\n```openui-lang\nroot = Root(...)\n```\n\nWhen the user asks a question rather than requesting a UI change, answer in plain text only and do not emit code; the existing UI stays unchanged. When the user requests a change, return only the changed or new statements inside the fenced block.".to_owned()
}

fn additional_rules_section(rules: &[String]) -> String {
    let mut lines = vec!["## Additional Rules".to_owned(), String::new()];
    for rule in rules {
        lines.push(format!("- {rule}"));
    }
    lines.join("\n")
}

const ACTION_EXPRESSION: &str = "ActionExpression";

fn has_restricted_action_slot(library: &ValidatedLibrary) -> bool {
    library.components().iter().any(|component| {
        component.props.iter().any(|prop| {
            prop.action_refs
                .iter()
                .any(|action| action != ACTION_EXPRESSION)
        })
    })
}

fn has_action_expression(library: &ValidatedLibrary) -> bool {
    library.components().iter().any(|component| {
        component.props.iter().any(|prop| {
            prop.action_refs
                .iter()
                .any(|action| action == ACTION_EXPRESSION)
        })
    })
}

fn has_action_surface(library: &ValidatedLibrary) -> bool {
    !library.actions().is_empty()
        || has_action_expression(library)
        || has_restricted_action_slot(library)
}
