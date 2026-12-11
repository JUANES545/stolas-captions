use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=windows.rc");
    println!("cargo:rerun-if-changed=../assets/stolas/stolas.ico");
    println!("cargo:rerun-if-env-changed=RC_x86_64_pc_windows_gnu");
    let obj = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stolas-preview.o");
    let rc = env::var_os("RC_x86_64_pc_windows_gnu").unwrap_or_else(|| "windres".into());
    let result = Command::new(rc)
        .args([
            "--target",
            "pe-x86-64",
            "--input",
            "windows.rc",
            "--output-format=coff",
            "--output",
        ])
        .arg(&obj)
        .status()
        .expect("start Windows resource compiler");
    assert!(result.success(), "resource compilation failed: {result}");
    println!("cargo:rustc-link-arg={}", obj.display());
    // Nested Win32/GPUI callbacks and unoptimized view builders exceed GNU's 1 MiB PE default.
    println!("cargo:rustc-link-arg=--stack=8388608");
}
