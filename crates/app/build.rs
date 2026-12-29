//! The icon of the program file on Windows.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/form.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "windows" || var("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }
    let out = PathBuf::from(var("OUT_DIR")).join("icon.o");
    let done = ["x86_64-w64-mingw32-windres", "windres"].into_iter().any(|tool| {
        Command::new(tool)
            .args(["-I", "assets", "assets/form.rc", "-O", "coff", "-o"])
            .arg(&out)
            .status()
            .is_ok_and(|s| s.success())
    });
    if done {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=no windres: the program file has no icon");
    }
}
