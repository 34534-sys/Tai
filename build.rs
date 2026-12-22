use std::{env, path::PathBuf, process::Command};
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    // Embedding adds a segment and section to the Mach-O load commands.
    // Reserve space so a release link cannot place __text under those commands.
    println!("cargo:rustc-link-arg=-Wl,-headerpad,0x1000");
    for name in ["metal", "ui"] {
        println!("cargo:rerun-if-changed=src/{name}.m");
        let obj = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("tai-{name}.o"));
        let target = env::var("TARGET").unwrap();
        let arch = if target.starts_with("aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let status = Command::new("clang")
            .args([
                "-arch",
                arch,
                "-mmacosx-version-min=11.0",
                "-fobjc-arc",
                "-fno-modules",
                "-O3",
                "-c",
                &format!("src/{name}.m"),
                "-o",
            ])
            .arg(&obj)
            .status()
            .expect("Apple clang required");
        assert!(status.success(), "could not compile Metal bridge");
        println!("cargo:rustc-link-arg={}", obj.display());
    }
    println!("cargo:rustc-link-lib=objc");
}
