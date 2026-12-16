use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows-gnu") {
        return;
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());

    // Versionsinfo der EXE aus Cargo.toml erzeugen, damit nur eine Stelle gepflegt wird
    let v = env!("CARGO_PKG_VERSION");
    let num = |i: usize| -> u32 {
        v.split(['.', '-', '+']).nth(i).and_then(|p| p.parse().ok()).unwrap_or(0)
    };
    let header = format!(
        "#define VER_NUM {},{},{},0\n#define VER_STR \"{}\"\n",
        num(0), num(1), num(2), v
    );
    std::fs::write(out_dir.join("version.h"), header).unwrap();

    let out = out_dir.join("app_res.o");
    let status = Command::new("x86_64-w64-mingw32-windres")
        .current_dir("assets")
        .arg("-I")
        .arg(&out_dir)
        .args(["app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .expect("windres nicht gefunden");
    assert!(status.success(), "windres fehlgeschlagen");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
