//! Roles: named bundles of settings for a task. Ask reads its own (`.ask/roles/*.md`) and the
//! agent files people already keep for Claude Code (`.claude/agents/*.md`) and OpenCode
//! (`.opencode/agents/*.md`), from the task's folder up to its repository's top, then from the
//! home folder. The nearest file with a name wins.
//!
//! A role file is Markdown with a `---` header of `key: value` lines; the body is the role's
//! instructions. What another host's file says is mapped as far as it carries over: its tool
//! names to ask's, and a model only if it is written the way ask names models.

use crate::protocol::Role;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Another host's tool name as ask's, if ask has that tool.
fn tool(name: &str) -> Option<&'static str> {
    Some(match name.trim().to_ascii_lowercase().as_str() {
        "read" => "read",
        "grep" => "grep",
        "glob" | "ls" | "list" => "list",
        "edit" | "multiedit" => "edit",
        "write" => "write",
        "bash" | "shell" => "shell",
        "git" => "git",
        _ => return None,
    })
}

/// Reads one role file. `own` is ask's own format, taken as written.
fn parse(text: &str, stem: &str, source: &Path, own: bool) -> Role {
    let mut role = Role {
        name: stem.to_string(),
        description: None,
        model: None,
        effort: None,
        prompt: None,
        tools: None,
        write: None,
        source: Some(source.to_string_lossy().into_owned()),
    };
    let (header, body) = match text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---")) {
        Some((header, body)) => (header, body.trim_start_matches('-').trim()),
        None => ("", text.trim()),
    };
    if !body.is_empty() {
        role.prompt = Some(body.to_string());
    }
    let mut listing = false;
    let mut listed: Vec<String> = Vec::new();
    for line in header.lines() {
        // A list or map under `tools:`, one entry a line: `- Read`, or OpenCode's `edit: false`.
        if listing && line.starts_with([' ', '-', '\t']) {
            let entry = line.trim().trim_start_matches('-').trim();
            match entry.split_once(':') {
                Some((name, off)) if off.trim() == "false" => {
                    if matches!(tool(name), Some("edit" | "write")) {
                        role.write = Some(false);
                    }
                }
                Some((name, _)) => listed.push(name.to_string()),
                None => listed.push(entry.to_string()),
            }
            continue;
        }
        listing = false;
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches(['"', '\'']);
        match (key.trim(), value) {
            ("tools", "") => listing = true,
            ("tools", value) => listed.extend(
                value
                    .trim_matches(['[', ']'])
                    .split(',')
                    .map(|s| s.trim().trim_matches(['"', '\'']).to_string()),
            ),
            (_, "") => {}
            ("name", value) => role.name = value.to_string(),
            ("description", value) => role.description = Some(value.to_string()),
            ("effort", value) => role.effort = Some(value.to_string()),
            ("write", value) => role.write = Some(value == "true"),
            // Only a name ask could resolve; `sonnet` or `inherit` leaves the default model.
            ("model", value) if own || value.contains('/') => role.model = Some(value.to_string()),
            _ => {}
        }
    }
    if !listed.is_empty() {
        let mut names: Vec<String> = Vec::new();
        for name in listed.iter().filter_map(|n| if own { Some(n.as_str()) } else { tool(n) }) {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
        if role.write.is_none() && names.iter().any(|n| ["edit", "write", "shell"].contains(&n.as_str())) {
            role.write = Some(true);
        }
        role.tools = Some(names);
    }
    role
}

fn folders(dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    let mut at = Some(dir);
    while let Some(here) = at {
        for (sub, own) in [
            (".ask/roles", true),
            (".claude/agents", false),
            (".opencode/agents", false),
            (".opencode/agent", false),
        ] {
            out.push((here.join(sub), own));
        }
        if here.join(".git").exists() {
            break;
        }
        at = here.parent();
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.extend([
            (home.join(".ask/roles"), true),
            (home.join(".claude/agents"), false),
            (home.join(".config/opencode/agents"), false),
        ]);
    }
    out
}

/// Every role a task in `dir` can name, nearest first.
pub fn roles(dir: &Path) -> Vec<Role> {
    let mut found: Vec<Role> = Vec::new();
    for (folder, own) in folders(dir) {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "md"))
            .collect();
        paths.sort();
        for path in paths {
            let (Ok(text), Some(stem)) = (fs::read_to_string(&path), path.file_stem().and_then(|s| s.to_str())) else {
                continue;
            };
            let role = parse(&text, stem, &path, own);
            if !found.iter().any(|r| r.name == role.name) {
                found.push(role);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_own_roles_and_other_hosts_agent_files() {
        let dir = crate::tools::tests::temp("roles");
        for sub in [".git", ".ask/roles", ".claude/agents", ".opencode/agents", "src"] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        fs::write(
            dir.join(".ask/roles/reviewer.md"),
            "---\ndescription: Finds bugs\nmodel: openai/gpt-5\nwrite: false\ntools: read, grep\n---\nReview for races.\n",
        )
        .unwrap();
        fs::write(
            dir.join(".claude/agents/fixer.md"),
            "---\nname: fixer\ndescription: \"Fixes things\"\ntools: Read, Edit, Bash, WebFetch\nmodel: sonnet\n---\n\nFix it.\n",
        )
        .unwrap();
        fs::write(dir.join(".claude/agents/reviewer.md"), "---\nname: reviewer\n---\nShadowed.\n").unwrap();
        fs::write(
            dir.join(".opencode/agents/docs.md"),
            "---\ndescription: Writes docs\nmodel: anthropic/claude-sonnet-5-6\ntools:\n  write: false\n  bash: false\n---\nWrite docs.\n",
        )
        .unwrap();
        let all = roles(&dir.join("src"));
        let named = |name: &str| all.iter().find(|r| r.name == name).unwrap().clone();

        let reviewer = named("reviewer");
        assert_eq!(
            (reviewer.prompt.as_deref(), reviewer.model.as_deref(), reviewer.write),
            (Some("Review for races."), Some("openai/gpt-5"), Some(false))
        );
        assert_eq!(reviewer.tools, Some(vec!["read".to_string(), "grep".to_string()]));
        let fixer = named("fixer");
        assert_eq!(
            (fixer.description.as_deref(), fixer.model, fixer.write),
            (Some("Fixes things"), None, Some(true))
        );
        assert_eq!(fixer.tools, Some(vec!["read".to_string(), "edit".to_string(), "shell".to_string()]));
        let docs = named("docs");
        assert_eq!(
            (docs.model.as_deref(), docs.write, docs.tools),
            (Some("anthropic/claude-sonnet-5-6"), Some(false), None)
        );
    }
}
