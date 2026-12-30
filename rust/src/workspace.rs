//! A write task's workspace: a disposable copy of its folder with a `.git` of its own, and the
//! patch that comes out of it. The task never touches the real checkout; the caller applies the
//! patch, or doesn't.
//!
//! In a repository the copy is a clone that borrows the repository's objects, checked out at a
//! snapshot of the folder as it is, uncommitted and untracked files included. Ignored files
//! (dependencies, build output, environment files) are not in it. Outside a repository the
//! files are copied.

use crate::{
    fence::Fence,
    git::metadata,
    protocol::{Change, Changed, Patch},
    stop::Stop,
    store::Copied,
    tools::bounded,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Git as ask runs it for itself: no hooks, no filesystem monitor, a fixed identity.
fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "commit.gpgSign=false",
    ]);
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    for who in ["AUTHOR", "COMMITTER"] {
        cmd.env(format!("GIT_{who}_NAME"), "ask")
            .env(format!("GIT_{who}_EMAIL"), "ask@localhost");
    }
    cmd
}

fn output(mut cmd: Command, what: &str) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    Err(format!("{what}: {}", String::from_utf8_lossy(&out.stderr).trim()))
}

fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = git(dir);
    cmd.args(args);
    output(cmd, &format!("git {}", args[0]))
}

const FILES: usize = 20_000;

fn copy(from: &Path, to: &Path, count: &mut usize) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?.flatten() {
        let (name, kind) = (entry.file_name(), entry.file_type().map_err(|e| e.to_string())?);
        if name == ".git" || name == "node_modules" {
            continue;
        }
        *count += 1;
        if *count > FILES {
            return Err(format!(
                "the folder holds more than {FILES} files, too many to copy; make it a git repository"
            ));
        }
        let (source, target) = (entry.path(), to.join(&name));
        if kind.is_dir() {
            copy(&source, &target, count)?;
        } else if kind.is_symlink() {
            let link = fs::read_link(&source).map_err(|e| e.to_string())?;
            std::os::unix::fs::symlink(link, &target).map_err(|e| e.to_string())?;
        } else if kind.is_file() {
            fs::copy(&source, &target).map_err(|e| format!("{}: {e}", source.display()))?;
        }
    }
    Ok(())
}

/// Copies the folder `dir` to `to`, which must not exist yet.
pub fn make(dir: &Path, to: &Path) -> Result<Copied, String> {
    let to_text = to.to_string_lossy().into_owned();
    let Ok(top) = run(dir, &["rev-parse", "--show-toplevel"]).map(PathBuf::from) else {
        copy(dir, to, &mut 0)?;
        run(to, &["init", "-q"])?;
        run(to, &["add", "-A"])?;
        run(to, &["commit", "-q", "--allow-empty", "-m", "ask: the folder as it was"])?;
        return Ok(Copied {
            dir: to_text.clone(),
            root: to_text,
            snapshot: run(to, &["rev-parse", "HEAD"])?,
            base: None,
        });
    };
    // Snapshot the working tree through a throwaway index, so the real one is left alone.
    let index = to.with_extension("index");
    if let Some(parent) = index.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let real = top.join(run(&top, &["rev-parse", "--git-path", "index"])?);
    if real.exists() {
        fs::copy(&real, &index).map_err(|e| format!("{}: {e}", real.display()))?;
    }
    let with_index = |args: &[&str]| {
        let mut cmd = git(&top);
        cmd.args(args).env("GIT_INDEX_FILE", &index);
        output(cmd, &format!("git {}", args[0]))
    };
    let snapshot = (|| {
        with_index(&["add", "-A"])?;
        let tree = with_index(&["write-tree"])?;
        let base = run(&top, &["rev-parse", "-q", "--verify", "HEAD"]).ok();
        let mut commit = vec!["commit-tree", &tree, "-m", "ask: the folder as it was"];
        if let Some(base) = &base {
            commit.extend(["-p", base]);
        }
        Ok::<_, String>((run(&top, &commit)?, base))
    })();
    let _ = fs::remove_file(&index);
    let (snapshot, base) = snapshot?;
    let mut clone = git(&top);
    clone.args(["clone", "-q", "--shared", "--no-checkout"]).arg(&top).arg(to);
    output(clone, "git clone")?;
    run(to, &["checkout", "-q", "--detach", &snapshot])?;
    let inside = match dir.strip_prefix(&top) {
        Ok(below) if !below.as_os_str().is_empty() => to.join(below),
        _ => to.to_path_buf(),
    };
    Ok(Copied {
        dir: inside.to_string_lossy().into_owned(),
        root: to_text,
        snapshot,
        base,
    })
}

/// Writes what the task changed in its copy to `out`, as a patch `git apply` takes, and lists
/// the files. `None` when nothing changed. Runs behind the fence where there is one, because a
/// task that had a shell could have changed the copy's Git settings.
pub async fn patch(copied: &Copied, scratch: &Path, out: &Path) -> Result<Option<Patch>, String> {
    let root = Path::new(&copied.root);
    let (diff, names) = (scratch.join("patch"), scratch.join("names"));
    let (diff_out, names_out) = (format!("--output={}", diff.display()), format!("--output={}", names.display()));
    let steps: [&[&str]; 3] = [
        &["add", "-A"],
        &[
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            &diff_out,
            &copied.snapshot,
        ],
        &[
            "diff",
            "--cached",
            "--name-status",
            "--no-renames",
            "-z",
            &names_out,
            &copied.snapshot,
        ],
    ];
    for step in steps {
        let mut argv = vec!["git", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"];
        argv.extend(step);
        let ran = match Fence::find() {
            Ok(fence) => {
                bounded(
                    fence.command(root, scratch, true, &metadata(root), &argv),
                    120,
                    &Stop::default(),
                    4096,
                )
                .await?
            }
            Err(_) => {
                let mut cmd = tokio::process::Command::new("git");
                cmd.args(&argv[1..]).current_dir(root);
                bounded(cmd, 120, &Stop::default(), 4096).await?
            }
        };
        if ran.code != Some(0) {
            return Err(format!("git {}: {}{}", step[0], ran.ended.unwrap_or_default(), ran.err));
        }
    }
    let listed = fs::read_to_string(&names).map_err(|e| format!("reading the changed files: {e}"))?;
    let mut parts = listed.split('\0');
    let mut files = Vec::new();
    while let (Some(status), Some(path)) = (parts.next(), parts.next()) {
        let change = match status {
            "A" => Change::Added,
            "D" => Change::Deleted,
            _ => Change::Modified,
        };
        files.push(Changed {
            path: path.to_string(),
            change,
        });
    }
    if files.is_empty() {
        let _ = fs::remove_file(out);
        return Ok(None);
    }
    fs::copy(&diff, out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Some(Patch {
        path: out.to_string_lossy().into_owned(),
        base: copied.base.clone(),
        files,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{git::tests::git as user_git, tools::tests::temp};

    #[tokio::test]
    async fn a_copy_holds_uncommitted_work_and_its_patch_applies_to_the_real_folder() {
        let root = temp("copy");
        let real = root.join("real");
        fs::create_dir_all(real.join("src")).unwrap();
        user_git(&real, &["init", "-q", "-b", "main"]);
        fs::write(real.join("src/a.txt"), "one\n").unwrap();
        fs::write(real.join(".gitignore"), ".env\n").unwrap();
        user_git(&real, &["add", "."]);
        user_git(&real, &["commit", "-qm", "start"]);
        fs::write(real.join("src/a.txt"), "one\ntwo\n").unwrap();
        fs::write(real.join("new.txt"), "untracked\n").unwrap();
        fs::write(real.join(".env"), "TOKEN=x\n").unwrap();
        let status = user_git(&real, &["status", "--porcelain"]);

        let copied = make(&real.join("src"), &root.join("copy")).unwrap();
        let top = Path::new(&copied.root);
        assert_eq!(Path::new(&copied.dir), top.join("src"));
        assert_eq!(fs::read_to_string(top.join("src/a.txt")).unwrap(), "one\ntwo\n");
        assert!(top.join("new.txt").exists() && !top.join(".env").exists());
        assert_eq!(copied.base.as_deref(), Some(user_git(&real, &["rev-parse", "HEAD"]).trim()));
        // The real checkout is exactly as it was: same status, nothing staged.
        assert_eq!(user_git(&real, &["status", "--porcelain"]), status);

        let scratch = temp("scratch");
        assert_eq!(patch(&copied, &scratch, &root.join("patch")).await.unwrap(), None);
        fs::write(top.join("src/a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(top.join("src/b.txt"), "b\n").unwrap();
        fs::remove_file(top.join("new.txt")).unwrap();
        let made = patch(&copied, &scratch, &root.join("patch")).await.unwrap().unwrap();
        let changes: Vec<(&str, Change)> = made.files.iter().map(|f| (f.path.as_str(), f.change)).collect();
        assert_eq!(
            changes,
            [
                ("new.txt", Change::Deleted),
                ("src/a.txt", Change::Modified),
                ("src/b.txt", Change::Added)
            ]
        );
        user_git(&real, &["apply", &made.path]);
        assert_eq!(fs::read_to_string(real.join("src/a.txt")).unwrap(), "one\ntwo\nthree\n");
        assert!(real.join("src/b.txt").exists() && !real.join("new.txt").exists());
    }

    #[tokio::test]
    async fn a_folder_that_is_no_repository_is_copied_file_by_file() {
        let root = temp("plain");
        let real = root.join("real");
        fs::create_dir_all(real.join("node_modules/x")).unwrap();
        fs::write(real.join("a.txt"), "one\n").unwrap();
        // Keep Git from finding a repository above the temp folder.
        let copied = make(&real, &root.join("copy")).unwrap();
        assert_eq!(copied.base, None);
        let top = Path::new(&copied.root);
        assert!(top.join("a.txt").exists() && !top.join("node_modules").exists());
        fs::write(top.join("a.txt"), "two\n").unwrap();
        let made = patch(&copied, &temp("scratch"), &root.join("patch")).await.unwrap().unwrap();
        assert_eq!(
            made.files,
            [Changed {
                path: "a.txt".into(),
                change: Change::Modified
            }]
        );
        assert!(fs::read_to_string(&made.path).unwrap().contains("-one\n+two"));
    }
}
