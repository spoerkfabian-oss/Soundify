//! `cargo xtask check` runs all checks before a commit; `cargo xtask bundle <crate>
//! --release` builds the VST3 and CLAP files (nih-plug's bundler).

use std::process::{Command, ExitCode};

/// Every command must succeed before a commit.
const CHECKS: [&[&str]; 4] = [
    &["fmt", "--all", "--", "--check"],
    &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ],
    &["test", "--workspace"],
    // Alone, the plugin has no measuring points for Timesaver; above, the app switches them on
    // for the whole workspace.
    &["clippy", "-p", "soundify-plugin", "--", "-D", "warnings"],
];

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("check") {
        return check();
    }
    match nih_plug_xtask::main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn check() -> ExitCode {
    for args in CHECKS {
        println!("== cargo {}", args.join(" "));
        let ok = Command::new("cargo")
            .args(args)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            println!("FAILED: cargo {}", args.join(" "));
            return ExitCode::FAILURE;
        }
    }
    println!("ALLGREEN");
    ExitCode::SUCCESS
}
