mod build;
mod doctor;
mod idle_probe;
mod package;
mod placement;
mod process_generation;
mod project;
mod scaffold;
mod test;

use std::env;
use std::process::ExitCode;

const USAGE: &str = "\
aepic — After Effects AEGP panel plugin toolchain

Usage:
  aepic new <dir>        Scaffold a plugin project from the template
  aepic build            Build + package (+ --install) the current project
  aepic test             Run verification (--unit / --e2e)
  aepic doctor           Diagnose local AE SDK, After Effects, and tooling
  aepic package          Assemble a built cdylib into a signed .bundle
";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        None | Some("--help") | Some("-h") | Some("help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        // CLI / template / framework share one version: scaffolded
        // projects pin framework crates to git tag `v<version>`.
        Some("--version") | Some("-V") | Some("version") => {
            println!("aepic {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("new") => scaffold::run(&args.collect::<Vec<_>>()),
        Some("build") => build::run(&args.collect::<Vec<_>>()),
        Some("test") => test::run(&args.collect::<Vec<_>>()),
        Some("doctor") => doctor::run(),
        Some("package") => package::run(&args.collect::<Vec<_>>()),
        Some(other) => {
            eprintln!("error: unknown command '{other}'\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
