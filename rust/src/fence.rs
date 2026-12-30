//! The fence around commands ask runs for a task: `shell`, the `git` tool, and ask's own Git
//! calls inside a copy. A fenced command reads the system, the toolchains on PATH and the task's
//! folder, writes only where it was told, and has no network.
//!
//! On Linux, bubblewrap gives the namespaces and `ask.sandbox` (native/sandbox.c) applies
//! Landlock and seccomp inside them. On macOS, `sandbox-exec` runs the command under a Seatbelt
//! profile written here. Where neither works, [`Fence::find`] fails and the tools that need a
//! fence are not offered: there is no unfenced mode.
//!
//! The macOS half is a port of the TypeScript one. Its tests run on a Mac in CI, except that
//! nothing there tries the network: the profile's text is checked instead.

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};

#[derive(Debug, Clone)]
pub struct Fence(Kind);

#[derive(Debug, Clone)]
enum Kind {
    Linux { helper: PathBuf, bwrap: PathBuf },
    Seatbelt,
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

/// The system folders every command needs to read.
fn system() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &[
            "/usr",
            "/bin",
            "/sbin",
            "/System",
            "/Library/Developer",
            "/Library/Frameworks",
            "/dev",
            "/private/etc",
            "/private/var/select",
            "/private/var/db/xcode_select_link",
        ]
    } else {
        &[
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
        ]
    }
}

const SEATBELT: &str = "/usr/bin/sandbox-exec";
const DEVICES: [&str; 4] = ["/dev/null", "/dev/zero", "/dev/full", "/dev/tty"];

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
    if cfg!(target_os = "macos") {
        let works = runs(
            Path::new(SEATBELT),
            &["-p", "(version 1)(allow default)(deny network*)", "/usr/bin/true"],
        )
        .is_some();
        return if works {
            Ok(Fence(Kind::Seatbelt))
        } else {
            Err("Seatbelt (sandbox-exec) is unavailable".into())
        };
    }
    if !cfg!(target_os = "linux") {
        return Err("ask can't fence commands on this platform".into());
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
    Ok(Fence(Kind::Linux { helper, bwrap }))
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

/// The Seatbelt profile for a command: everything denied, then running programs, reading
/// `read`, writing `write`, Unix sockets only in writable folders, and no IP networking.
fn profile(read: &[PathBuf], write: &[PathBuf]) -> String {
    let quoted = |path: &Path| serde_json::to_string(&path.to_string_lossy()).unwrap_or_default();
    let under = |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|p| format!("(subpath {})", quoted(p)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    // Every folder above a readable one, so the way down to it can be looked at.
    let mut above: Vec<&Path> = Vec::new();
    for path in read {
        for parent in path.ancestors().skip(1).filter(|p| *p != Path::new("/")) {
            if !above.contains(&parent) {
                above.push(parent);
            }
        }
    }
    let mut lines = vec![
        "(version 1)".to_string(),
        "(deny default)".into(),
        "(allow process-exec process-fork)".into(),
        "(allow signal (target same-sandbox))".into(),
        "(allow process-info* (target same-sandbox))".into(),
        "(allow sysctl-read)".into(),
        "(allow ipc-posix-sem ipc-posix-shm)".into(),
        "(allow pseudo-tty)".into(),
        r#"(allow iokit-open (iokit-registry-entry-class "RootDomainUserClient"))"#.into(),
        r#"(allow mach-lookup (global-name "com.apple.system.opendirectoryd.libinfo") (global-name "com.apple.system.notification_center") (global-name "com.apple.dnssd.service"))"#.into(),
        // dyld opens the root directory while locating the shared cache; no descendants granted.
        r#"(allow file-read* (literal "/"))"#.into(),
        r#"(allow file-read-metadata (literal "/var") (literal "/var/db") (literal "/etc") (literal "/tmp"))"#.into(),
        format!("(allow file-read* {})", under(read)),
        format!("(allow file-read-metadata {})", above.iter().map(|p| format!("(literal {})", quoted(p))).collect::<Vec<_>>().join(" ")),
        format!("(allow file-write* {})", under(write)),
        // F_MAKECOMPRESSED and F_TRANSFEREXTENTS change a file through a read-only descriptor.
        "(deny system-fcntl (fcntl-command 80 110))".into(),
        r##"(allow file-write-data file-ioctl (literal "/dev/null") (literal "/dev/zero") (literal "/dev/tty") (regex #"^/dev/ttys[0-9]+$"))"##.into(),
        format!("(allow network-outbound (remote unix-socket {}))", under(write)),
    ];
    lines.retain(|line| !line.ends_with("* )") && !line.ends_with("metadata )"));
    lines.join("\n")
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
        // Rules are by real path: on macOS the temp folder is reached through a symlink.
        let (dir, scratch) = (
            dir.canonicalize().unwrap_or(dir.to_path_buf()),
            scratch.canonicalize().unwrap_or(scratch.to_path_buf()),
        );
        let (dir, scratch) = (dir.as_path(), scratch.as_path());
        let read: Vec<PathBuf> = [dir, scratch]
            .into_iter()
            .map(Path::to_path_buf)
            .chain(system().iter().map(PathBuf::from))
            .chain(toolchains())
            .chain(also.iter().cloned())
            .collect();
        let writable: Vec<PathBuf> = write
            .then(|| dir.to_path_buf())
            .into_iter()
            .chain([scratch.to_path_buf()])
            .collect();
        let mut cmd = match &self.0 {
            Kind::Seatbelt => {
                let mut cmd = tokio::process::Command::new(SEATBELT);
                cmd.arg("-p").arg(profile(&read, &writable));
                cmd
            }
            Kind::Linux { helper, bwrap } => {
                let mut cmd = tokio::process::Command::new(bwrap);
                cmd.args(NAMESPACES);
                for w in &writable {
                    cmd.arg("--bind").arg(w).arg(w);
                }
                cmd.args(["--proc", "/proc", "--dev", "/dev", "--"]).arg(helper);
                for r in &read {
                    cmd.arg("-r").arg(r);
                }
                for w in writable.iter().cloned().chain(DEVICES.map(PathBuf::from)) {
                    cmd.arg("-w").arg(w);
                }
                cmd
            }
        };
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

    #[test]
    fn the_seatbelt_profile_allows_only_what_the_command_was_given() {
        let made = profile(&[PathBuf::from("/work/app"), PathBuf::from("/usr")], &[PathBuf::from("/work/app")]);
        assert!(made.starts_with("(version 1)\n(deny default)\n"));
        assert!(made.contains(r#"(allow file-read* (subpath "/work/app") (subpath "/usr"))"#));
        assert!(made.contains(r#"(allow file-read-metadata (literal "/work"))"#));
        assert!(made.contains(r#"(allow file-write* (subpath "/work/app"))"#));
        assert!(made.contains(r#"(allow network-outbound (remote unix-socket (subpath "/work/app")))"#));
        // No rule lets a packet out: the only network line is for Unix sockets in a writable folder.
        assert_eq!(made.matches("network").count(), 1);
    }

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
            "echo in > a.txt; echo out > {0}/b.txt 2>/dev/null; cat {0}/s.txt 2>/dev/null || echo unread; echo $HOME; cat /proc/net/dev | wc -l; test -z \"$SSH_AUTH_SOCK$ANTHROPIC_API_KEY\" && echo clean",
            other.display()
        );
        std::fs::write(other.join("s.txt"), "outside").unwrap();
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
            text.contains(&format!("{}/home", scratch.display()))
                && text.contains("clean")
                && text.contains("unread")
                && !text.contains("outside"),
            "{text}"
        );
        // Only the loopback device is in a fresh network namespace: two header lines and `lo`.
        if cfg!(target_os = "linux") {
            assert!(text.lines().any(|l| l.trim() == "3"), "{text}");
        }

        let out = fence
            .command(&dir, &scratch, false, &[], &["/bin/sh", "-c", "echo no > c.txt"])
            .output()
            .await
            .unwrap();
        assert!(!out.status.success() && !dir.join("c.txt").exists());
    }
}
