//! `snek release` by itself, which this package's tests run without building the rest of `snek`.

use clap::Parser;
use snek_release::{Checks, Command};
use std::process::ExitCode;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

fn main() -> ExitCode {
    snek_release::wrap_rustc();
    // Most tests are of the planner, and need neither rustdoc nor `cargo-semver-checks`. Only this program has the switch.
    let checks = match std::env::var_os("SNEK_RELEASE_TEST_FEATURES_ONLY") {
        Some(_) => Checks::FeaturesOnly,
        None => Checks::All,
    };
    Cli::parse().command.run(checks).unwrap_or_else(|error| {
        eprintln!("error: {error:#}");
        ExitCode::from(2)
    })
}
