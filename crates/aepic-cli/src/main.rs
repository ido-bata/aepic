mod doctor;
mod package;
mod sdk;

use std::env;
use std::process::ExitCode;

const USAGE: &str = "\
aepic — After Effects AEGP panel plugin toolchain

Usage:
  aepic doctor    Diagnose local AE SDK, After Effects, and helper tooling
  aepic package   Assemble a built cdylib into a signed .plugin bundle

Other commands (new, build, test) arrive with the v0.1.0 template work.
See https://github.com/ido-bata/aepic for the roadmap.
";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        None | Some("--help") | Some("-h") | Some("help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("doctor") => doctor::run(),
        Some("package") => package::run(&args.collect::<Vec<_>>()),
        Some(other) => {
            eprintln!("error: unknown command '{other}'\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
