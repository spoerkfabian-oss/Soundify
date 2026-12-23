//! `cargo xtask check` runs all checks before a commit; `cargo xtask bundle <crate>
//! --release` builds the VST3 and CLAP files (nih-plug's bundler).

use std::process::{Command, ExitCode};

/// Every command must succeed before a commit.
const CHECKS: [&[&str]; 5] = [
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
    // The build that records for the Timesaver profiler.
    &[
        "clippy",
        "-p",
        "soundify-app",
        "--features",
        "profiling",
        "--",
        "-D",
        "warnings",
    ],
    &["test", "-p", "soundify-profiling", "--features", "on"],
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
