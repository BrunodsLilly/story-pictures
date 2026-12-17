//! `cargo xtask deps` checks that dependencies point inward.
//! `cargo xtask check` runs that plus formatting, lints and tests.

use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::{Command, ExitCode},
};

use cargo_metadata::{DependencyKind, MetadataCommand, Package};

const CRATES: &[&str] = &["agent", "domain", "person", "prompts", "ports", "usecases"];

/// The workspace crates each crate may use. Test-only dependencies are free.
fn allowed() -> BTreeMap<&'static str, &'static [&'static str]> {
    BTreeMap::from([
        ("domain", &[][..]),
        ("prompts", &["domain"]),
        ("ports", &["domain"]),
        ("person", &["domain", "ports"]),
        ("usecases", &["domain", "person", "ports", "prompts"]),
        ("anthropic", &["domain", "https", "ports"]),
        ("fakes", &["domain", "ports"]),
        ("files", &["domain", "ports"]),
        ("gemini", &["domain", "https", "ports"]),
        ("html", &["domain", "ports"]),
        // No adapter itself: what the paid adapters share.
        ("https", &["domain", "ports"]),
        ("keychain", &["domain", "ports"]),
        ("shrink", &["domain", "ports"]),
        ("sqlite", &["domain", "ports"]),
        ("xai", &["domain", "https", "ports"]),
        (
            "bootstrap",
            &[
                "agent",
                "anthropic",
                "domain",
                "fakes",
                "files",
                "gemini",
                "html",
                "https",
                "keychain",
                "person",
                "ports",
                "shrink",
                "sqlite",
                "usecases",
                "xai",
            ],
        ),
        ("cli", &["bootstrap", "domain", "ports"]),
        // Runs an AI agent, which gets its tools handed to it as `ports::driving`
        // traits. It must never use `person`, nor `bootstrap` or `usecases`, which
        // lead to `person`.
        ("agent", &["domain", "ports"]),
        ("xtask", &[]),
    ])
}

/// Outside crates that only one crate may use, so that the network, the Keychain
/// and the decoding of pictures each have a single way in.
const RESERVED: &[(&str, &str)] = &[
    ("image", "shrink"),
    ("security-framework", "keychain"),
    ("ureq", "https"),
];

fn main() -> ExitCode {
    let ok = match std::env::args().nth(1).as_deref() {
        Some("deps") => deps(),
        Some("check") => {
            deps()
                && cargo(&["fmt", "--all", "--check"])
                && cargo(&[
                    "clippy",
                    "-q",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ])
                && cargo(&["test", "-q", "--workspace"])
        }
        _ => {
            eprintln!("usage: cargo xtask <deps|check>");
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn cargo(args: &[&str]) -> bool {
    println!("cargo {}", args.join(" "));
    Command::new("cargo")
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

fn deps() -> bool {
    let metadata = match MetadataCommand::new().no_deps().exec() {
        Ok(metadata) => metadata,
        Err(e) => {
            eprintln!("cannot read the workspace: {e}");
            return false;
        }
    };
    let packages = metadata.workspace_packages();
    let names: Vec<String> = packages.iter().map(|p| p.name.to_string()).collect();
    let rules = allowed();
    let mut problems = Vec::new();
    for package in packages {
        let name = package.name.to_string();
        let Some(may_use) = rules.get(name.as_str()) else {
            problems.push(format!("{name} has no rule in xtask"));
            continue;
        };
        let inside = CRATES.contains(&name.as_str());
        for dependency in &package.dependencies {
            if dependency.kind != DependencyKind::Normal {
                continue;
            }
            let other = dependency.name.as_str();
            if names.iter().any(|n| n == other) {
                if !may_use.contains(&other) {
                    problems.push(format!("{name} must not use {other}"));
                }
            } else if inside && other != "thiserror" {
                problems.push(format!("{name} is on the inside and must not use {other}"));
            }
            let owner = RESERVED.iter().find(|(used, _)| *used == other);
            if let Some((_, owner)) = owner.filter(|(_, owner)| *owner != name) {
                problems.push(format!("only {owner} may use {other}, not {name}"));
            }
        }
        if inside {
            problems.extend(outside_calls(package));
        }
    }
    for problem in &problems {
        eprintln!("deps: {problem}");
    }
    problems.is_empty()
}

/// The inside never touches the disk, the network or other programs.
fn outside_calls(package: &Package) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(root) = package.manifest_path.parent() else {
        return problems;
    };
    let mut folders = vec![root.join("src").into_std_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                problems.extend(banned(&path));
            }
        }
    }
    problems
}

fn banned(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    ["std::fs", "std::net", "std::process", "std::env"]
        .iter()
        .filter(|word| text.contains(**word))
        .map(|word| format!("{} uses {word}", path.display()))
        .collect()
}
