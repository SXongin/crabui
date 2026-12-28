//! Thin binary entry point for the `crabui` command-line tool.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    crabui_cli::run(std::env::args_os())
}
