//! `aepic new <dir>` — scaffold a plugin project from the template
//! embedded in this binary at compile time. The installed CLI carries
//! everything it needs; no repo checkout is required at run time.

use include_dir::{include_dir, Dir};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// `template/` inside this crate, embedded so `aepic new` works from any
/// install location (crates.io, `cargo install --git`, checkout). It must
/// live under the crate root or `cargo publish` would not package it.
static TEMPLATE: Dir = include_dir!("$CARGO_MANIFEST_DIR/template");

const USAGE: &str = "\
Usage: aepic new <dir> [--name <Display Name>]

Scaffolds a buildable aepic plugin project (aepic.toml, Cargo.toml,
build.rs, src/, scripts/, tests/) from the bundled template.
";

pub fn run(args: &[String]) -> ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut display: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                i += 1;
                match args.get(i) {
                    Some(v) if !v.starts_with('-') => display = Some(v.clone()),
                    _ => {
                        eprintln!("error: --name requires a display name\n\n{USAGE}");
                        return ExitCode::from(2);
                    }
                }
            }
            "-h" | "--help" | "help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other if !other.starts_with('-') && dir.is_none() => dir = Some(PathBuf::from(other)),
            other => {
                eprintln!("error: unexpected argument '{other}'\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(dir) = dir else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };

    let dir_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-plugin")
        .to_string();
    // The display name is substituted into TOML/JSON/Markdown template
    // files verbatim; reject characters that would corrupt them.
    if let Some(name) = &display {
        if name.is_empty()
            || name
                .chars()
                .any(|c| c.is_control() || c == '"' || c == '\\')
        {
            eprintln!("error: --name must not be empty or contain quotes, backslashes, or control characters");
            return ExitCode::from(2);
        }
    }
    let slug = slugify(display.as_deref().unwrap_or(&dir_name));
    let plugin_name = display.unwrap_or_else(|| title_case(&slug));
    let mut crate_name = slug.replace('_', "-");
    // Cargo derives the lib target name from the package name; a leading
    // digit would produce an invalid Rust identifier.
    if crate_name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
    {
        crate_name = format!("plugin-{crate_name}");
    }
    let match_name = format!("AEpic_{}", pascal(&slug));
    let id = format!("com.aepic.{crate_name}");
    // Framework deps in the generated manifest pin the crates.io version
    // matching this CLI's version, keeping CLI / template / framework in
    // lockstep once the release is published.
    let aepic_version = env!("CARGO_PKG_VERSION");

    if dir.exists()
        && std::fs::read_dir(&dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
    {
        eprintln!("error: {} is not empty", dir.display());
        return ExitCode::FAILURE;
    }
    if let Err(e) = copy_dir(
        &TEMPLATE,
        &dir,
        Path::new(""),
        &Substitutions {
            plugin_name: &plugin_name,
            match_name: &match_name,
            id: &id,
            crate_name: &crate_name,
            aepic_version,
        },
    ) {
        eprintln!("error: scaffold failed: {e}");
        return ExitCode::FAILURE;
    }

    // The generated aepic.toml must satisfy the same contract `aepic
    // build` enforces; fail the scaffold rather than emit a project
    // that cannot build.
    if let Err(e) = aepic_build::project::load(&dir) {
        eprintln!("error: generated aepic.toml failed validation: {e}");
        return ExitCode::FAILURE;
    }

    println!("created {}", dir.display());
    println!();
    println!("next steps:");
    println!("  cd {}", dir.display());
    println!("  bun install        # or: npm install");
    println!("  aepic build --install");
    println!("  aepic test --e2e");
    ExitCode::SUCCESS
}

struct Substitutions<'a> {
    plugin_name: &'a str,
    match_name: &'a str,
    id: &'a str,
    crate_name: &'a str,
    aepic_version: &'a str,
}

fn copy_dir(
    dir: &Dir,
    project_root: &Path,
    rel_dir: &Path,
    subs: &Substitutions,
) -> io::Result<()> {
    for entry in dir.entries() {
        // `path()` is relative to the include root, not this dir;
        // `file_name()` yields the single component to join onto rel_dir.
        // `.tpl` sources (e.g. Cargo.toml.tpl) are written without the
        // suffix so the template dir itself is never a cargo project.
        let name = entry.path().file_name().unwrap_or_default();
        let name = name
            .to_str()
            .and_then(|n| n.strip_suffix(".tpl"))
            .unwrap_or_else(|| name.to_str().unwrap_or(""));
        let rel = rel_dir.join(name);
        let to = project_root.join(&rel);
        if let Some(file) = entry.as_file() {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // Substitution is text-only: binary assets (images, fonts)
            // are copied verbatim — `from_utf8_lossy` could otherwise
            // corrupt them or, worse, match a literal "{{" byte pair.
            match std::str::from_utf8(file.contents()) {
                Ok(text) if text.contains("{{") => {
                    let replaced = text
                        .replace("{{PLUGIN_NAME}}", subs.plugin_name)
                        .replace("{{MATCH_NAME}}", subs.match_name)
                        .replace("{{IDENTIFIER}}", subs.id)
                        .replace("{{CRATE_NAME}}", subs.crate_name)
                        .replace("{{AEPIC_VERSION}}", subs.aepic_version);
                    std::fs::write(&to, replaced)?;
                }
                _ => std::fs::write(&to, file.contents())?,
            }
        } else if let Some(sub) = entry.as_dir() {
            std::fs::create_dir_all(&to)?;
            copy_dir(sub, project_root, &rel, subs)?;
        }
    }
    Ok(())
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    let mut last_dash = true;
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "my-plugin".into()
    } else {
        out
    }
}

fn title_case(slug: &str) -> String {
    slug.split('-')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pascal(slug: &str) -> String {
    slug.split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}
