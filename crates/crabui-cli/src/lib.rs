//! # `crabui-cli`
//!
//! Stateless command-line tools for validating OpenUI Lang programs and
//! inspecting their compilation results. The crate exposes a thin library
//! entry point so the binary stays a small `clap` wrapper, while integration
//! tests drive the installed `crabui` binary as a process.
//!
//! The CLI is offline and stateless: it reads only its arguments, stdin, and
//! explicitly named files, writes payloads to stdout and diagnostics to
//! stderr, and never performs network access or persists state.

#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use crabui::diagnostics::DiagnosticSeverity;
use crabui::prompt::ToolDescriptor;
use crabui::{
    Diagnostic, LibrarySpec, Limits, ProgramSnapshot, PromptOptions, SpecErrors, ValidatedLibrary,
    generate_system_prompt, parse_with,
};
use crabui_channel_feishu::feishu_library;
use crabui_channel_feishu::{FeishuChannel, FeishuConfig, MessageRecord, feishu_system_prompt};
use serde_json::{Value, json};

mod diagnostics;

use diagnostics::CliError;
pub use diagnostics::format_diagnostic;

const INPUT_ERROR_CODE: &str = "input-error";
const LIBRARY_ERROR_CODE: &str = "library-error";
const TOOLS_ERROR_CODE: &str = "tools-error";
const OUTPUT_ERROR_CODE: &str = "output-error";
const TOOLS_READ_HINT: &str = "pass a readable JSON array of tool descriptors to `--tools`";
const TOOLS_PARSE_HINT: &str = "provide a JSON array of tool descriptor objects";
const TOOLS_SCHEMA_HINT: &str = "each tool object allows `name`, `description`, `input_schema`, `output_schema`, and `annotations`";
const INPUT_HINT: &str = "pass an existing source file path or `-` to read from stdin";
const LIBRARY_HINT: &str = "pass a readable LibrarySpec JSON file to `--library`";
const LIBRARY_PARSE_HINT: &str = "provide a valid LibrarySpec JSON document";
const LIBRARY_VALIDATION_HINT: &str = "correct the LibrarySpec schema and component declarations";

#[derive(Debug, Parser)]
#[command(
    name = "crabui",
    version,
    about = "Stateless command-line tools for OpenUI Lang programs."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate an OpenUI Lang program against a component library.
    Validate(ValidateArgs),
    /// Render an OpenUI Lang program as a Feishu Card JSON 2.0 document.
    Render(RenderArgs),
    /// Generate the deterministic system prompt for a component library.
    Prompt(PromptArgs),
}

#[derive(Debug, Args)]
struct PromptArgs {
    /// Path to a custom LibrarySpec JSON file (defaults to the built-in Feishu library).
    #[arg(long, value_name = "PATH")]
    library: Option<PathBuf>,

    /// Path to a strict JSON array of tool descriptor objects.
    #[arg(long, value_name = "FILE")]
    tools: Option<PathBuf>,

    /// Force tool-call guidance on.
    #[arg(long, conflicts_with = "no_tool_calls")]
    tool_calls: bool,

    /// Force tool-call guidance off.
    #[arg(long, conflicts_with = "tool_calls")]
    no_tool_calls: bool,

    /// Force state-binding guidance on.
    #[arg(long, conflicts_with = "no_bindings")]
    bindings: bool,

    /// Force state-binding guidance off.
    #[arg(long, conflicts_with = "bindings")]
    no_bindings: bool,

    /// Include built-in function guidance even when tool calls and bindings are off.
    #[arg(long)]
    builtin_functions: bool,

    /// Include edit-mode guidance.
    #[arg(long)]
    edit_mode: bool,

    /// Include inline-mode guidance.
    #[arg(long)]
    inline_mode: bool,
}

#[derive(Debug, Args)]
struct ValidateArgs {
    /// Path to a raw OpenUI Lang source file, or `-` to read from stdin.
    #[arg(value_name = "SOURCE")]
    source: PathBuf,

    /// Path to a custom LibrarySpec JSON file (defaults to the built-in Feishu library).
    #[arg(long, value_name = "PATH")]
    library: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct RenderArgs {
    /// Path to a raw OpenUI Lang source file, or `-` to read from stdin.
    #[arg(value_name = "SOURCE")]
    source: PathBuf,

    /// Render the Streaming preview instead of the default Ready card.
    #[arg(long)]
    streaming: bool,
}

/// Runs the CLI with the supplied process arguments and returns the exit code.
///
/// `--help` and `--version` print to stdout and exit `0`; malformed invocations
/// print a usage error to stderr and exit `2`.
pub fn run<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let exit_code = error.exit_code();
            if error.print().is_err() && exit_code == 0 {
                return ExitCode::from(1);
            }
            return ExitCode::from(exit_code as u8);
        }
    };
    match cli.command {
        Command::Validate(args) => run_validate(args),
        Command::Render(args) => run_render(args),
        Command::Prompt(args) => run_prompt(args),
    }
}

fn run_validate(args: ValidateArgs) -> ExitCode {
    let source = match read_source(&args.source) {
        Ok(source) => source,
        Err(error) => {
            emit_errors(std::slice::from_ref(&error));
            return ExitCode::from(1);
        }
    };
    let library = match select_library(args.library.as_deref()) {
        Ok(library) => library,
        Err(errors) => {
            emit_errors(&errors);
            return ExitCode::from(1);
        }
    };
    let snapshot = parse_with(&source, &library, &Limits::default());
    let valid = report_is_valid(&snapshot);
    let report = json!({
        "valid": valid,
        "diagnostics": snapshot.diagnostics(),
        "unresolved": snapshot.unresolved(),
        "orphans": snapshot.orphans(),
        "incomplete": snapshot.is_incomplete(),
    });
    let mut stdout = io::stdout().lock();
    let write_result = writeln!(stdout, "{report}").and_then(|()| stdout.flush());
    if let Err(error) = write_result {
        emit_errors(&[CliError::new(
            OUTPUT_ERROR_CODE,
            format!("failed to write validation report to stdout: {error}"),
        )
        .with_hint("ensure stdout is writable")]);
        return ExitCode::from(1);
    }
    ExitCode::from(u8::from(!valid))
}

fn run_render(args: RenderArgs) -> ExitCode {
    let source = match read_source(&args.source) {
        Ok(source) => source,
        Err(error) => {
            emit_errors(std::slice::from_ref(&error));
            return ExitCode::from(1);
        }
    };
    let channel = match FeishuChannel::new(FeishuConfig::default()) {
        Ok(channel) => channel,
        Err(error) => {
            emit_errors(&[CliError::new(
                LIBRARY_ERROR_CODE,
                format!("failed to construct Feishu channel: {error}"),
            )
            .with_hint("the built-in Feishu library must validate")]);
            return ExitCode::from(1);
        }
    };
    let result = if args.streaming {
        let (mut session, _initial) = channel.open_streaming();
        session.push_source(&source)
    } else {
        channel.open_ready(&MessageRecord::new(source)).1
    };
    let has_error = result
        .diagnostics
        .iter()
        .any(|diagnostic| !is_warning_diagnostic(diagnostic));
    let card = result.card.as_json();
    let mut stdout = io::stdout().lock();
    let write_result = writeln!(stdout, "{card}").and_then(|()| stdout.flush());
    if let Err(error) = write_result {
        emit_errors(&[CliError::new(
            OUTPUT_ERROR_CODE,
            format!("failed to write card JSON to stdout: {error}"),
        )
        .with_hint("ensure stdout is writable")]);
        return ExitCode::from(1);
    }
    if let Err(error) = write_render_diagnostics(&result.diagnostics) {
        emit_errors(&[CliError::new(
            OUTPUT_ERROR_CODE,
            format!("failed to write diagnostics to stderr: {error}"),
        )
        .with_hint("ensure stderr is writable")]);
        return ExitCode::from(1);
    }
    ExitCode::from(u8::from(has_error))
}

fn write_render_diagnostics(diagnostics: &[Diagnostic]) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    for diagnostic in diagnostics {
        writeln!(stderr, "{}", format_diagnostic(diagnostic))?;
    }
    stderr.flush()
}

fn run_prompt(args: PromptArgs) -> ExitCode {
    let tools = match args.tools.as_deref().map(load_tools).transpose() {
        Ok(tools) => tools.unwrap_or_default(),
        Err(error) => {
            emit_errors(&[error]);
            return ExitCode::from(1);
        }
    };
    let options = prompt_options(&args, tools);
    let prompt = match args.library.as_deref() {
        None => feishu_system_prompt(&options),
        Some(path) => match select_library(Some(path)) {
            Ok(library) => generate_system_prompt(&library, &options),
            Err(errors) => {
                emit_errors(&errors);
                return ExitCode::from(1);
            }
        },
    };
    let mut stdout = io::stdout().lock();
    let write_result = stdout
        .write_all(prompt.as_bytes())
        .and_then(|()| stdout.flush());
    if let Err(error) = write_result {
        emit_errors(&[CliError::new(
            OUTPUT_ERROR_CODE,
            format!("failed to write prompt text to stdout: {error}"),
        )
        .with_hint("ensure stdout is writable")]);
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn prompt_options(args: &PromptArgs, tools: Vec<ToolDescriptor>) -> PromptOptions {
    let mut options = PromptOptions::default();
    if let Some(value) = paired_flag(args.tool_calls, args.no_tool_calls) {
        options = options.tool_calls(value);
    }
    if let Some(value) = paired_flag(args.bindings, args.no_bindings) {
        options = options.bindings(value);
    }
    options = options
        .builtin_functions(args.builtin_functions)
        .edit_mode(args.edit_mode)
        .inline_mode(args.inline_mode)
        .tools(tools);
    options
}

fn load_tools(path: &Path) -> Result<Vec<ToolDescriptor>, CliError> {
    let text = fs::read_to_string(path).map_err(|error| {
        CliError::new(
            TOOLS_ERROR_CODE,
            format!("failed to read tools file: {error}"),
        )
        .with_location(path.to_string_lossy())
        .with_hint(TOOLS_READ_HINT)
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|error| {
        CliError::new(
            TOOLS_ERROR_CODE,
            format!("failed to parse tools JSON: {error}"),
        )
        .with_location(path.to_string_lossy())
        .with_hint(TOOLS_PARSE_HINT)
    })?;
    let items = value.as_array().ok_or_else(|| {
        CliError::new(TOOLS_ERROR_CODE, "tools JSON must be an array of objects")
            .with_location(path.to_string_lossy())
            .with_hint(TOOLS_PARSE_HINT)
    })?;
    let mut tools = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        tools.push(parse_tool(path, index, item)?);
    }
    Ok(tools)
}

fn parse_tool(path: &Path, index: usize, value: &Value) -> Result<ToolDescriptor, CliError> {
    let location = format!("{}#/{index}", path.display());
    let location_ref = location.as_str();
    let object = value.as_object().ok_or_else(|| {
        CliError::new(TOOLS_ERROR_CODE, "tool descriptor must be a JSON object")
            .with_location(location_ref)
            .with_hint(TOOLS_SCHEMA_HINT)
    })?;
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "name" | "description" | "input_schema" | "output_schema" | "annotations"
        ) {
            return Err(CliError::new(
                TOOLS_ERROR_CODE,
                format!("unknown field `{key}` in tool descriptor"),
            )
            .with_location(location_ref)
            .with_hint(TOOLS_SCHEMA_HINT));
        }
    }
    let name = object.get("name").ok_or_else(|| {
        CliError::new(
            TOOLS_ERROR_CODE,
            "tool descriptor is missing required field `name`",
        )
        .with_location(location_ref)
        .with_hint(TOOLS_SCHEMA_HINT)
    })?;
    let name = name.as_str().ok_or_else(|| {
        CliError::new(
            TOOLS_ERROR_CODE,
            "tool descriptor field `name` must be a string",
        )
        .with_location(location_ref)
        .with_hint(TOOLS_SCHEMA_HINT)
    })?;
    if name.trim().is_empty() {
        return Err(CliError::new(
            TOOLS_ERROR_CODE,
            "tool descriptor field `name` must not be empty",
        )
        .with_location(location_ref)
        .with_hint(TOOLS_SCHEMA_HINT));
    }
    let mut descriptor = ToolDescriptor::new(name);
    if let Some(description) = object.get("description") {
        let description = description.as_str().ok_or_else(|| {
            CliError::new(
                TOOLS_ERROR_CODE,
                "tool descriptor field `description` must be a string",
            )
            .with_location(location_ref)
            .with_hint(TOOLS_SCHEMA_HINT)
        })?;
        descriptor = descriptor.description(description);
    }
    if let Some(schema) = non_null_field(object, "input_schema", location_ref)? {
        descriptor = descriptor.input_schema(schema.clone());
    }
    if let Some(schema) = non_null_field(object, "output_schema", location_ref)? {
        descriptor = descriptor.output_schema(schema.clone());
    }
    if let Some(annotations) = non_null_field(object, "annotations", location_ref)? {
        descriptor = descriptor.annotations(annotations.clone());
    }
    Ok(descriptor)
}

fn non_null_field<'a>(
    object: &'a serde_json::Map<String, Value>,
    field: &str,
    location: &str,
) -> Result<Option<&'a Value>, CliError> {
    match object.get(field) {
        None => Ok(None),
        Some(value) if value.is_null() => Err(CliError::new(
            TOOLS_ERROR_CODE,
            format!("tool descriptor field `{field}` must not be null"),
        )
        .with_location(location)
        .with_hint(TOOLS_SCHEMA_HINT)),
        Some(value) => Ok(Some(value)),
    }
}

fn paired_flag(enabled: bool, disabled: bool) -> Option<bool> {
    match (enabled, disabled) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Reads source text while buffering at most `limit` bytes.
///
/// At most `limit + 1` bytes are read from `reader`. `Ok(None)` means the input
/// exceeded `limit`; the over-limit bytes are never buffered or UTF-8 validated
/// because the caller substitutes [`oversized_source_placeholder`] to trigger
/// the core's canonical fatal `limit-exceeded` snapshot.
fn read_bounded_utf8(reader: impl Read, limit: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    reader
        .take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Ok(None);
    }
    String::from_utf8(bytes).map(Some).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        )
    })
}

/// Returns a bounded, valid UTF-8 source just over `limit`.
///
/// The parse and render paths only inspect that the source exceeds the default
/// source limit, so this placeholder reproduces their exact over-limit behavior
/// without retaining an untrusted oversized input in memory.
fn oversized_source_placeholder(limit: usize) -> String {
    " ".repeat(limit.saturating_add(1))
}

fn read_source(source: &Path) -> Result<String, CliError> {
    let limit = Limits::default().max_source_bytes();
    if source == Path::new("-") {
        let text = read_bounded_utf8(io::stdin().lock(), limit).map_err(|error| {
            CliError::new(
                INPUT_ERROR_CODE,
                format!("failed to read source from stdin: {error}"),
            )
            .with_location("<stdin>")
            .with_hint(INPUT_HINT)
        })?;
        Ok(text.unwrap_or_else(|| oversized_source_placeholder(limit)))
    } else {
        let text = fs::File::open(source)
            .and_then(|file| read_bounded_utf8(file, limit))
            .map_err(|error| {
                CliError::new(
                    INPUT_ERROR_CODE,
                    format!("failed to read source file: {error}"),
                )
                .with_location(source.to_string_lossy())
                .with_hint(INPUT_HINT)
            })?;
        Ok(text.unwrap_or_else(|| oversized_source_placeholder(limit)))
    }
}

fn select_library(path: Option<&Path>) -> Result<ValidatedLibrary, Vec<CliError>> {
    match path {
        None => feishu_library()
            .validate()
            .map_err(|errors| spec_errors_to_cli(None, &errors, "invalid built-in library")),
        Some(path) => {
            let text = fs::read_to_string(path).map_err(|error| {
                vec![
                    CliError::new(
                        LIBRARY_ERROR_CODE,
                        format!("failed to read library file: {error}"),
                    )
                    .with_location(path.to_string_lossy())
                    .with_hint(LIBRARY_HINT),
                ]
            })?;
            let spec = LibrarySpec::from_json_str(&text)
                .map_err(|errors| spec_errors_to_cli(Some(path), &errors, LIBRARY_PARSE_HINT))?;
            spec.validate()
                .map_err(|errors| spec_errors_to_cli(Some(path), &errors, LIBRARY_VALIDATION_HINT))
        }
    }
}

fn spec_errors_to_cli(path: Option<&Path>, errors: &SpecErrors, hint: &str) -> Vec<CliError> {
    let path = path.map(|path| path.to_string_lossy().into_owned());
    errors
        .iter()
        .map(|error| {
            let pointer = error.path();
            let location = match (path.as_deref(), pointer.is_empty()) {
                (Some(path), false) => Some(format!("{path}#{pointer}")),
                (Some(path), true) => Some(path.to_owned()),
                (None, false) => Some(pointer.to_owned()),
                (None, true) => None,
            };
            let mut diagnostic = CliError::new(error.code(), error.message());
            if let Some(location) = location {
                diagnostic = diagnostic.with_location(location);
            }
            diagnostic.with_hint(hint)
        })
        .collect()
}

fn emit_errors(errors: &[CliError]) {
    let mut stderr = io::stderr().lock();
    for error in errors {
        let _ = writeln!(stderr, "{error}");
    }
}

fn report_is_valid(snapshot: &ProgramSnapshot) -> bool {
    let has_failure_diagnostic = snapshot
        .diagnostics()
        .iter()
        .any(|diagnostic| !is_warning_diagnostic(diagnostic));
    !has_failure_diagnostic
        && snapshot.unresolved().is_empty()
        && snapshot.orphans().is_empty()
        && !snapshot.is_incomplete()
}

fn is_warning_diagnostic(diagnostic: &Diagnostic) -> bool {
    matches!(diagnostic.severity(), Some(DiagnosticSeverity::Warning))
}
