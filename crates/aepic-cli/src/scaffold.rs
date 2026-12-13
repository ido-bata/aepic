//! `aepic new <dir>` — scaffold a plugin project from `template/`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
                display = args.get(i).cloned();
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

    let template = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../template");
    if !template.is_dir() {
        eprintln!(
            "error: bundled template not found at {}",
            template.display()
        );
        eprintln!("       (aepic must run from a repo checkout or installed layout)");
        return ExitCode::FAILURE;
    }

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
    let crate_name = slug.replace('_', "-");
    let match_name = format!("AEpic_{}", pascal(&slug));
    let id = format!("com.aepic.{crate_name}");
    let aepic_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."));

    if dir.exists()
        && std::fs::read_dir(&dir)
            .map(|mut d| d.next().is_some())
            .unwrap_or(false)
    {
        eprintln!("error: {} is not empty", dir.display());
        return ExitCode::FAILURE;
    }
    if let Err(e) = copy_tree(
        &template,
        &dir,
        Path::new(""),
        &Substitutions {
            plugin_name: &plugin_name,
            match_name: &match_name,
            id: &id,
            crate_name: &crate_name,
            aepic_root: &aepic_root,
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
    aepic_root: &'a Path,
}

fn copy_tree(
    src: &Path,
    project_root: &Path,
    rel_dir: &Path,
    subs: &Substitutions,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == "target" || name_str == "node_modules" || name_str == ".git" {
            continue;
        }
        let from = entry.path();
        let rel = rel_dir.join(&name);
        let to = project_root.join(&rel);
        let ty = entry.file_type()?;
        if ty.is_dir() {
            std::fs::create_dir_all(&to)?;
            copy_tree(&from, project_root, &rel, subs)?;
        } else {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let bytes = std::fs::read(&from)?;
            let text = String::from_utf8_lossy(&bytes);
            if text.contains("{{") {
                let replaced = text
                    .replace("{{PLUGIN_NAME}}", subs.plugin_name)
                    .replace("{{MATCH_NAME}}", subs.match_name)
                    .replace("{{IDENTIFIER}}", subs.id)
                    .replace("{{CRATE_NAME}}", subs.crate_name)
                    .replace("{{AEPIC_ROOT}}", &subs.aepic_root.display().to_string());
                std::fs::write(&to, replaced)?;
            } else {
                std::fs::write(&to, &bytes)?;
            }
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
