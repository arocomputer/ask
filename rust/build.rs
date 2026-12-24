// Compiles ask.sandbox, the Linux fence helper, from native/sandbox.c when a C compiler is
// there, and tells the crate where it landed. Without one the crate still builds, and the
// helper has to be found at run time (see fence.rs).
use std::{env, path::PathBuf, process::Command};

fn main() {
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../native/sandbox.c");
    println!("cargo:rerun-if-changed={}", source.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") || !source.exists() {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("ask.sandbox");
    let built = Command::new("cc").args(["-std=c11", "-O2", "-o"]).arg(&out).arg(&source).status();
    if matches!(built, Ok(s) if s.success()) {
        println!("cargo:rustc-env=ASK_SANDBOX_BUILT={}", out.display());
    }
}
