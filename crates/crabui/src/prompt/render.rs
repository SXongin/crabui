//! Prompt text rendering.

use super::options::PromptOptions;
use crate::library::ValidatedLibrary;

const DEFAULT_PREAMBLE: &str = "You are an assistant that replies using openui-lang, a declarative UI \
language for generative interfaces. Respond with a single openui-lang program only: no markdown \
fences and no prose before or after it.";

/// Generates the deterministic OpenUI 1.0 system prompt for a validated
/// library and prompt options.
pub fn generate_system_prompt(library: &ValidatedLibrary, options: &PromptOptions) -> String {
    let effective_tool_calls = options.tool_calls.unwrap_or(!options.tools.is_empty());
    let effective_bindings = options.bindings.unwrap_or(effective_tool_calls);
    let show_builtins = effective_tool_calls || effective_bindings || options.builtin_functions;
    let _ = (
        &options.tools,
        &options.examples,
        &options.tool_examples,
        &options.additional_rules,
        options.edit_mode,
        options.inline_mode,
    );

    let mut parts: Vec<String> = Vec::new();
    let preamble = options.preamble.as_deref().unwrap_or(DEFAULT_PREAMBLE);
    if !preamble.is_empty() {
        parts.push(preamble.to_owned());
    }

    parts.push(syntax_section(library, effective_bindings));
    parts.push(component_section(library, effective_bindings));

    let show_functions = show_builtins || !library.functions().is_empty();
    if show_functions {
        parts.push(functions_section(library, show_builtins));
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
        lines.push("8. `$name = default` declares a state variable; a prop typed `$binding<type>` accepts a `$name` reference. An undeclared `$name` used in a program is created with a null default.".to_owned());
    }
    lines.join("\n")
}

fn format_entry(signature: &str, description: Option<&str>) -> String {
    match description {
        Some(description) if !description.is_empty() => format!("{signature} — {description}"),
        _ => signature.to_owned(),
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
    if has_restricted_action_slot(library) {
        lines.push(
            "Action props written as `@Name | @Name` accept only the listed actions.".to_owned(),
        );
    }
    lines.push(String::new());
    for component in library.components() {
        lines.push(format_entry(
            &component.signature,
            component.description.as_deref(),
        ));
    }
    lines.join("\n")
}

fn functions_section(library: &ValidatedLibrary, show_builtins: bool) -> String {
    let mut lines = vec!["## Built-in Functions".to_owned(), String::new()];
    if show_builtins {
        lines.push("Built-in functions use the `@` prefix. Call them with positional arguments and do not invent other built-in functions.".to_owned());
        lines.push(String::new());
        lines.push("@Count(array: any[]) → number — Number of elements in the array".to_owned());
        lines.push(
            "@First(array: any[]) → any — First element of the array, or null when empty"
                .to_owned(),
        );
        lines.push(
            "@Last(array: any[]) → any — Last element of the array, or null when empty".to_owned(),
        );
        lines.push(
            "@Sum(array: any[]) → number — Sum of the numeric values in the array".to_owned(),
        );
        lines.push(
            "@Avg(array: any[]) → number — Average of the numeric values in the array".to_owned(),
        );
        lines.push("@Min(array: any[]) → number — Smallest numeric value in the array".to_owned());
        lines.push("@Max(array: any[]) → number — Largest numeric value in the array".to_owned());
        lines.push("@Filter(array: any[], field: string, operator: \"==\" | \"!=\" | \">\" | \"<\" | \">=\" | \"<=\" | \"contains\", value: any) → any[] — Keeps elements whose field matches the operator and value".to_owned());
        lines.push("@Sort(array: any[], field: string, direction?: \"asc\" | \"desc\") → any[] — Stable sort by field, ascending unless direction is \"desc\"".to_owned());
        lines.push("@Round(number: number, decimals?: number) → number — Rounds a number to the given number of decimals, default 0".to_owned());
        lines.push("@Abs(number: number) → number — Absolute value of a number".to_owned());
        lines.push(
            "@Floor(number: number) → number — Rounds a number down to an integer".to_owned(),
        );
        lines.push("@Ceil(number: number) → number — Rounds a number up to an integer".to_owned());
        lines.push("@Each(array: any[], varName: string, template: any) → any[] — Evaluates a template for every element; varName is bound only inside the inline template".to_owned());
    }
    if !library.functions().is_empty() {
        if show_builtins {
            lines.push(String::new());
            lines.push("### Custom Functions".to_owned());
            lines.push(String::new());
        }
        lines.push("Custom functions are pure, synchronous, and called with the `@` prefix like built-ins.".to_owned());
        lines.push(String::new());
        for function in library.functions() {
            lines.push(format_entry(
                &format!("@{}", function.signature),
                function.description.as_deref(),
            ));
        }
    }
    lines.join("\n")
}

fn action_section(library: &ValidatedLibrary, tool_calls: bool, bindings: bool) -> String {
    let mut lines = vec![
        "## Actions".to_owned(),
        String::new(),
        "An action prop accepts a single action directly without a wrapper, or several actions inside `Action([...])`. A plain array of actions is data, not an `Action`. Actions run in order.".to_owned(),
        String::new(),
        "Write action steps with the `@` prefix. Available steps:".to_owned(),
    ];
    if tool_calls {
        lines
            .push("@Run(ref: Query | Mutation) — Runs a mutation or re-fetches a query".to_owned());
    }
    lines.push("@ToAssistant(message: string, context?: any) — Sends a message and optional context to the assistant".to_owned());
    lines.push("@OpenUrl(url: string) — Opens a URL".to_owned());
    if bindings {
        lines.push("@Set(variable: any, value: any) — Sets a state variable to a value".to_owned());
        lines.push(
            "@Reset(variable: any) — Restores state variables to their declared defaults"
                .to_owned(),
        );
    }
    for action in library.actions() {
        lines.push(format_entry(
            &format!("@{}", action.signature),
            action.description.as_deref(),
        ));
    }
    lines.join("\n")
}

fn streaming_section(library: &ValidatedLibrary, tool_calls: bool, bindings: bool) -> String {
    let root_step = match library.root() {
        Some(root) => format!("`root = {root}(...)` first so the outer frame appears immediately"),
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

fn has_restricted_action_slot(library: &ValidatedLibrary) -> bool {
    library
        .components()
        .iter()
        .any(|component| component.signature.contains('@'))
}

fn has_action_surface(library: &ValidatedLibrary) -> bool {
    !library.actions().is_empty()
        || library.components().iter().any(|component| {
            component.signature.contains('@') || component.signature.contains("ActionExpression")
        })
}
