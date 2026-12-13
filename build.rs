use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows-gnu") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app_res.o");
    let status = Command::new("x86_64-w64-mingw32-windres")
        .current_dir("assets")
        .args(["app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .expect("windres nicht gefunden");
    assert!(status.success(), "windres fehlgeschlagen");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
