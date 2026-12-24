//! The `git` tool: lets every task, read-only ones included, see what changed and why (status,
//! diff, log, show, blame) and look around the repository (grep, ls-files, ls-tree, rev-parse,
//! rev-list, merge-base, cat-file, and branch and tag held to listing). Every command here only
//! reads. Environment files stay closed as they are to `read` and `grep`: none may be named, and
//! diff, log, show and grep leave them out. It runs behind the fence without write access, since
//! Git may execute configured filters even for status, and it turns off external diffs,
//! signature checks, the filesystem monitor, the pager and optional locks. It takes no option
//! that writes a file, reads outside the repository or starts a program.

use crate::{
    fence::Fence,
    model::Spec,
    tools::{Context, bounded, secret},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

const COMMANDS: [&str; 14] = [
    "status",
    "diff",
    "log",
    "show",
    "blame",
    "grep",
    "ls-files",
    "ls-tree",
    "rev-parse",
    "rev-list",
    "merge-base",
    "cat-file",
    "branch",
    "tag",
];
const LIMIT: usize = 32 * 1024;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern written in this file")
}

/// Options no command here takes. After a command, -c and -C are that command's own flags
/// (grep's count and context), not Git's config and directory options, which only come before.
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(--output|--no-index|--ext-diff|--textconv|--filters|--exec|--git-dir|--work-tree|--upload-pack|--receive-pack|--open-files-in-pager|-O)",
    )
});
/// branch and tag can also create, move and delete, so only these flags pass and --list is
/// added, which makes any other word a pattern to match and never a name to create.
static BRANCH: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(-a|-r|-v|-vv|-l|-i|--all|--remotes|--verbose|--list|--ignore-case|--show-current|--(no-)?(contains|merged)|--points-at|--sort=.+|--format=.+)$",
    )
});
static TAG: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(-l|-i|-n\d*|--list|--ignore-case|--(no-)?(contains|merged)|--points-at|--sort=.+|--format=.+)$"));
/// grep can open a pager and cat-file can run filters, under names Git also takes shortened or
/// bundled, so they get only the flags listed here.
static GREP: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(--|-\d+|-[aIinwvhHEGPFlLcoWpqrz]*([ABCm]\d*|e.*)?|--(cached|and|or|not|all-match|ignore-case|word-regexp|invert-match|extended-regexp|basic-regexp|perl-regexp|fixed-strings|line-number|column|full-name|name-only|files-with-matches|files-without-match|only-matching|count|heading|break|show-function|function-context|quiet|null|text)|--(context|after-context|before-context|max-count|max-depth)(=\d+)?)$",
    )
});
static CATFILE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^-[tspe]$"));
/// Options that take no other pathspec. A file they name is still checked.
static ALONE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(--follow$|-L)"));

/// Git with the repository unable to start anything, whatever its config says.
const SAFETY: [&str; 13] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.pager=cat",
    "-c",
    "gpg.program=false",
    "-c",
    "log.showSignature=false",
    "-c",
    "diff.external=",
    "-c",
    "color.ui=false",
    "--no-pager",
];

/// Pathspecs that keep environment files out of what diff, log, show and grep print when no
/// file is named. A pathspec can't spare the examples, so those are left out here too; `read`
/// opens them.
const CLOSED: [&str; 2] = [":(exclude,glob)**/.env", ":(exclude,glob)**/.env.*"];

pub fn spec() -> Spec {
    Spec {
        name: "git".into(),
        description: r#"Run a read-only git command in the working directory: status, diff, log, show or blame, with their usual arguments, like ["diff", "--stat"], ["log", "-5", "--oneline"] or ["show", "HEAD~1:src/a.ts"]. Use it to see what changed (git diff for uncommitted work) and why. It also runs grep, ls-files, ls-tree, rev-parse, rev-list, merge-base and cat-file, and branch and tag to list."#.into(),
        input: json!({"type": "object", "properties": {"args": {"type": "array", "items": {"type": "string"}, "description": r#"The command and its arguments, like ["diff", "--stat"]"#}}, "required": ["args"], "additionalProperties": false}),
    }
}

/// Git folders a fenced command in `dir` must be able to read though they lie outside it: the
/// repository's shared `.git` (a worktree, or `dir` is a subfolder) and the object stores it
/// borrows from, as a task's copy does.
pub fn metadata(dir: &Path) -> Vec<PathBuf> {
    let asked = std::process::Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stderr(std::process::Stdio::null())
        .output();
    let Ok(out) = asked else { return Vec::new() };
    let common = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    if !out.status.success() || !common.is_absolute() {
        return Vec::new();
    }
    let mut all = Vec::new();
    if let Ok(borrowed) = std::fs::read_to_string(common.join("objects/info/alternates")) {
        all.extend(borrowed.lines().filter(|l| l.starts_with('/')).map(PathBuf::from));
    }
    if !common.starts_with(dir) {
        all.push(common);
    }
    all
}

/// Why the arguments are refused, or the arguments to run.
fn checked(dir: &Path, args: &[String]) -> Result<Vec<String>, String> {
    let Some((command, given)) = args.split_first().filter(|(c, _)| COMMANDS.contains(&c.as_str())) else {
        return Err(format!(
            "git takes one of {}; nothing here changes the repository",
            COMMANDS.join(", ")
        ));
    };
    let only = match command.as_str() {
        "grep" => Some(&GREP),
        "cat-file" => Some(&CATFILE),
        _ => None,
    };
    // blame's --contents and --ignore-revs-file print or parse any file they are given.
    let bad = given.iter().find(|a| {
        REFUSED.is_match(a)
            || (command == "blame" && (a.starts_with("--con") || a.starts_with("--ignore-revs")))
            || only.is_some_and(|allowed| a.starts_with('-') && !allowed.is_match(a))
    });
    if let Some(bad) = bad {
        return Err(format!("{bad} isn't allowed here"));
    }
    let mut rest: Vec<String> = given.to_vec();
    if let Some(listing) = match command.as_str() {
        "branch" => Some(&BRANCH),
        "tag" => Some(&TAG),
        _ => None,
    } {
        let current = given.iter().any(|a| a == "--show-current");
        let other = if current && given.len() > 1 {
            Some("--show-current with anything else".to_string())
        } else {
            given.iter().find(|a| a.starts_with('-') && !listing.is_match(a)).cloned()
        };
        if let Some(other) = other {
            return Err(format!("git {command} only lists here, and {other} isn't allowed"));
        }
        if !current {
            rest.insert(0, "--list".into());
        }
    }
    if command == "diff" {
        // Given a path outside the repository, diff compares plain files as with --no-index.
        for path in rest.iter().filter(|a| !a.starts_with('-')) {
            let mut depth = 0i32;
            for part in Path::new(path).components() {
                match part {
                    Component::ParentDir => depth -= 1,
                    Component::Normal(_) => depth += 1,
                    Component::RootDir if !Path::new(path).starts_with(dir) => depth = i32::MIN / 2,
                    _ => {}
                }
                if depth < 0 {
                    return Err(format!("{path} is outside the working directory"));
                }
            }
        }
    }
    // A file can be named plainly, after a revision (HEAD:.env) or inside an option
    // (-L1,5:.env). grep's own arguments are patterns; the pathspecs below cover its files.
    if command != "grep"
        && let Some(named) = rest.iter().find(|a| secret(a.rsplit(':').next().unwrap_or(a)))
    {
        return Err(format!("{named} names an environment file, which holds secrets"));
    }
    let mut run: Vec<String> = SAFETY.map(String::from).to_vec();
    run.push(command.clone());
    let off: &[&str] = match command.as_str() {
        "diff" => &["--no-ext-diff", "--no-textconv"],
        "log" | "show" => &["--no-ext-diff", "--no-textconv", "--no-show-signature"],
        "blame" | "grep" => &["--no-textconv"],
        _ => &[],
    };
    run.extend(off.iter().map(|s| s.to_string()));
    let separated = rest.iter().any(|a| a == "--");
    let lone = rest.iter().any(|a| ALONE.is_match(a));
    run.extend(rest);
    if ["diff", "log", "show", "grep"].contains(&command.as_str()) && !lone {
        if !separated {
            run.push("--".into());
        }
        run.extend(CLOSED.map(String::from));
    }
    Ok(run)
}

pub async fn run(input: &Value, ctx: &Context) -> Result<String, String> {
    let args: Vec<String> = input
        .get("args")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let run = checked(&ctx.dir, &args)?;
    let argv: Vec<&str> = std::iter::once("git").chain(run.iter().map(String::as_str)).collect();
    let mut cmd = Fence::find()?.command(&ctx.dir, &ctx.scratch, false, &metadata(&ctx.dir), &argv);
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_EXTERNAL_DIFF", "")
        .env("GIT_TERMINAL_PROMPT", "0");
    let ran = bounded(cmd, 120, &ctx.stop, 16 * 1024 * 1024).await?;
    if let Some(why) = ran.ended {
        return Err(why);
    }
    let code = ran.code.unwrap_or(1);
    // git grep exits 1 for no matches, which is an answer and not a failure.
    if args[0] == "grep" && code == 1 && ran.out.is_empty() && ran.err.is_empty() {
        return Ok("(no matches)".into());
    }
    let mut out = if ran.out.is_empty() && code == 0 {
        "(no output)".to_string()
    } else {
        ran.out
    };
    if out.len() > LIMIT {
        let total = out.len();
        let mut at = LIMIT;
        while !out.is_char_boundary(at) {
            at -= 1;
        }
        out.truncate(at);
        out += &format!(
            "\n[cut at {} KiB of {}; narrow it with a path, --stat or -n]",
            LIMIT / 1024,
            total / 1024
        );
    }
    if code == 0 {
        return Ok(out);
    }
    let stderr: String = ran.err.chars().take(4000).collect();
    Ok(format!(
        "exit {code}\n{out}{}",
        if stderr.is_empty() {
            String::new()
        } else {
            format!("stderr:\n{stderr}")
        }
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tools::tests::{context, temp};

    /// Runs the user's git with their own config out of the way.
    pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .envs([
                ("GIT_AUTHOR_NAME", "t"),
                ("GIT_AUTHOR_EMAIL", "t@t"),
                ("GIT_COMMITTER_NAME", "t"),
                ("GIT_COMMITTER_EMAIL", "t@t"),
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_reading_commands_and_flags_pass() {
        let dir = Path::new("/work");
        for bad in [
            &["commit", "-m", "x"][..],
            &["diff", "--output=x"],
            &["diff", "--no-index", "a", "b"],
            &["diff", "../other"],
            &["diff", "/etc/passwd"],
            &["grep", "-Oless", "x"],
            &["grep", "--open-files-in-pager=less", "x"],
            &["cat-file", "--filters", "HEAD:a"],
            &["branch", "-D", "main"],
            &["branch", "--show-current", "new"],
            &["tag", "-d", "v1"],
            &["blame", "--contents", "/etc/passwd", "a"],
            &["log", "--exec=x"],
        ] {
            assert!(checked(dir, &args(bad)).is_err(), "{bad:?}");
        }
        assert_eq!(checked(dir, &args(&["branch", "new"])).unwrap().last().unwrap(), "new");
        assert!(checked(dir, &args(&["branch", "new"])).unwrap().contains(&"--list".to_string()));
        assert!(checked(dir, &args(&["grep", "-n", "-C2", "x"])).is_ok());
        assert!(checked(dir, &args(&["diff", "/work/a.txt"])).is_ok());
    }

    #[tokio::test]
    async fn keeps_a_committed_environment_file_out_of_what_it_prints() {
        if Fence::find().is_err() {
            return eprintln!("no fence here; skipped");
        }
        let dir = temp("git");
        git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join(".env"), "TOKEN=hunter2\n").unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "start"]);
        std::fs::write(dir.join(".env"), "TOKEN=hunter3\n").unwrap();
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        let ctx = context(&dir, false);
        for named in [
            &["show", "HEAD:.env"][..],
            &["cat-file", "-p", "HEAD:.env"],
            &["log", "-p", "--", ".env"],
            &["log", "-L1,1:.env"],
            &["blame", ".env"],
        ] {
            assert!(
                run(&json!({ "args": named }), &ctx)
                    .await
                    .unwrap_err()
                    .contains("names an environment file"),
                "{named:?}"
            );
        }
        for unnamed in [
            &["diff"][..],
            &["log", "-p"],
            &["show", "HEAD"],
            &["grep", "-n", "TOKEN"],
            &["grep", "TOKEN", "HEAD"],
        ] {
            assert!(
                !run(&json!({ "args": unnamed }), &ctx).await.unwrap().contains("hunter"),
                "{unnamed:?}"
            );
        }
        assert!(
            run(&json!({"args": ["diff", "--", "a.txt"]}), &ctx)
                .await
                .unwrap()
                .contains("-one\n+two")
        );
        assert!(
            run(&json!({"args": ["log", "--follow", "--oneline", "--", "a.txt"]}), &ctx)
                .await
                .unwrap()
                .contains("start")
        );
        assert!(run(&json!({"args": ["status", "--short"]}), &ctx).await.unwrap().contains("a.txt"));
    }
}
