//! The fence around commands ask runs for a task: `shell`, the `git` tool, and ask's own Git
//! calls inside a copy. A fenced command reads the system, the toolchains on PATH and the task's
//! folder, writes only where it was told, and has no network.
//!
//! Linux only so far: bubblewrap gives the namespaces and `ask.sandbox` (native/sandbox.c)
//! applies Landlock and seccomp inside them. Without both, [`Fence::find`] fails and the tools
//! that need a fence are not offered: there is no unfenced mode.

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};

#[derive(Debug, Clone)]
pub struct Fence {
    helper: PathBuf,
    bwrap: PathBuf,
}

const NAMESPACES: [&str; 9] = [
    "--die-with-parent",
    "--new-session",
    "--unshare-user",
    "--unshare-pid",
    "--unshare-ipc",
    "--unshare-net",
    "--ro-bind",
    "/",
    "/",
];

const SYSTEM: [&str; 15] = [
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib32",
    "/lib64",
    "/libx32",
    "/etc",
    "/opt",
    "/proc",
    "/sys",
    "/dev",
    "/run/systemd/resolve",
    "/nix/store",
    "/snap",
];

/// What a fenced command keeps of ask's environment. Credentials are not among them.
const INHERITED: [&str; 10] = [
    "PATH",
    "LANG",
    "LANGUAGE",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
    "FORCE_COLOR",
    "CI",
    "TZ",
    "RUSTUP_HOME",
];

fn runs(path: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new(path)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn probe() -> Result<Fence, String> {
    if !cfg!(target_os = "linux") {
        return Err("ask can't fence commands on this platform yet".into());
    }
    let beside = |name: &str| env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(name)));
    let helpers = [
        env::var_os("ASK_SANDBOX_HELPER").map(PathBuf::from),
        beside("ask.sandbox"),
        option_env!("ASK_SANDBOX_BUILT").map(PathBuf::from),
    ];
    let helper = helpers
        .into_iter()
        .flatten()
        .find(|p| runs(p, &["--abi"]).and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v >= 1))
        .ok_or("ask.sandbox is missing, or this kernel has no Landlock")?;
    let path = env::var_os("PATH").unwrap_or_default();
    let mut wraps: Vec<PathBuf> = beside("ask.bwrap").into_iter().collect();
    wraps.extend(env::split_paths(&path).map(|dir| dir.join("bwrap")));
    let probe: Vec<&str> = NAMESPACES
        .iter()
        .copied()
        .chain(["--proc", "/proc", "--dev", "/dev", "--", "/bin/true"])
        .collect();
    let bwrap = wraps
        .into_iter()
        .find(|p| runs(p, &probe).is_some())
        .ok_or("bubblewrap is missing, or can't make user and network namespaces")?;
    Ok(Fence { helper, bwrap })
}

/// The folders on PATH and, for a `bin`, the installation around it, so tools work through their
/// symlinks. Never the home folder, anything holding it, or `~/.local`.
fn toolchains() -> Vec<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut dirs: Vec<PathBuf> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.is_absolute())
        .collect();
    dirs.extend([".rustup", ".cargo", ".nvm", ".bun", ".deno", ".pyenv", ".volta"].map(|d| home.join(d)));
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(real) = dir.canonicalize() else { continue };
        let around = real
            .file_name()
            .is_some_and(|n| n == "bin")
            .then(|| real.parent().map(Path::to_path_buf))
            .flatten();
        for d in [Some(real), around].into_iter().flatten() {
            if d != Path::new("/") && !home.starts_with(&d) && d != home.join(".local") && !out.contains(&d) {
                out.push(d);
            }
        }
    }
    out
}

impl Fence {
    /// The fence, or why there is none. Probed once.
    pub fn find() -> Result<&'static Fence, String> {
        static FOUND: OnceLock<Result<Fence, String>> = OnceLock::new();
        FOUND.get_or_init(probe).as_ref().map_err(Clone::clone)
    }

    /// `argv` as a command that runs in `dir` behind the fence. It may write `dir` only with
    /// `write`, and always `scratch`, which is also its HOME and temp folder. `also` names more
    /// it may read, such as a repository's `.git` that lies outside `dir`.
    pub fn command(&self, dir: &Path, scratch: &Path, write: bool, also: &[PathBuf], argv: &[&str]) -> tokio::process::Command {
        let mut cmd = tokio::process::Command::new(&self.bwrap);
        cmd.args(NAMESPACES);
        if write {
            cmd.arg("--bind").arg(dir).arg(dir);
        }
        cmd.arg("--bind")
            .arg(scratch)
            .arg(scratch)
            .args(["--proc", "/proc", "--dev", "/dev", "--"])
            .arg(&self.helper);
        for r in [dir, scratch]
            .into_iter()
            .map(Path::to_path_buf)
            .chain(SYSTEM.map(PathBuf::from))
            .chain(toolchains())
            .chain(also.iter().cloned())
        {
            cmd.arg("-r").arg(r);
        }
        if write {
            cmd.arg("-w").arg(dir);
        }
        cmd.arg("-w").arg(scratch);
        for dev in ["/dev/null", "/dev/zero", "/dev/full", "/dev/tty"] {
            cmd.args(["-w", dev]);
        }
        cmd.arg("--").args(argv).current_dir(dir).env_clear();
        for (key, value) in env::vars_os() {
            if key.to_str().is_some_and(|k| INHERITED.contains(&k) || k.starts_with("LC_")) {
                cmd.env(key, value);
            }
        }
        let home = scratch.join("home");
        let _ = std::fs::create_dir_all(&home);
        if env::var_os("RUSTUP_HOME").is_none()
            && let Some(rustup) = env::var_os("HOME").map(|h| PathBuf::from(h).join(".rustup")).filter(|p| p.exists())
        {
            cmd.env("RUSTUP_HOME", rustup);
        }
        cmd.env("HOME", home)
            .env("TMPDIR", scratch)
            .env("TMP", scratch)
            .env("TEMP", scratch)
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        // A commit inside a copy needs some identity; the patch that leaves it carries none.
        for who in ["AUTHOR", "COMMITTER"] {
            cmd.env(format!("GIT_{who}_NAME"), "ask")
                .env(format!("GIT_{who}_EMAIL"), "ask@localhost");
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_fenced_command_writes_only_where_it_may_and_has_no_network() {
        if !crate::tools::tests::fenced() {
            return;
        }
        let fence = Fence::find().unwrap();
        let root = crate::tools::tests::temp("fence");
        let (dir, scratch, other) = (root.join("dir"), root.join("scratch"), root.join("other"));
        for d in [&dir, &scratch, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        let script = format!(
            "echo in > a.txt; echo out > {}/b.txt 2>/dev/null; echo $HOME; cat /proc/net/dev | wc -l; test -z \"$SSH_AUTH_SOCK$ANTHROPIC_API_KEY\" && echo clean",
            other.display()
        );
        let out = fence
            .command(&dir, &scratch, true, &[], &["/bin/sh", "-c", &script])
            .env("ANTHROPIC_API_KEY", "")
            .output()
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(dir.join("a.txt").exists(), "{text} {}", String::from_utf8_lossy(&out.stderr));
        assert!(!other.join("b.txt").exists());
        assert!(
            text.contains(&format!("{}/home", scratch.display())) && text.contains("clean"),
            "{text}"
        );
        // Only the loopback device is in a fresh network namespace: two header lines and `lo`.
        assert!(text.lines().any(|l| l.trim() == "3"), "{text}");

        let out = fence
            .command(&dir, &scratch, false, &[], &["/bin/sh", "-c", "echo no > c.txt"])
            .output()
            .await
            .unwrap();
        assert!(!out.status.success() && !dir.join("c.txt").exists());
    }
}
