use std::{env, fs, path::PathBuf, process::Command};
/// The sources that Tai has inside, made small. `packed!` in `src/packed.rs` reads them.
fn pack() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("packed");
    for folder in ["code", "front", "src", "src/ui"] {
        println!("cargo:rerun-if-changed={folder}");
        fs::create_dir_all(out.join(folder)).expect("a folder for packed files");
        for file in fs::read_dir(folder).expect("a folder of Tai") {
            let path = file.expect("a file of Tai").path();
            if path.is_file() {
                let text = fs::read(&path).expect("a file of Tai");
                let small = miniz_oxide::deflate::compress_to_vec(&text, 9);
                fs::write(out.join(&path), small).expect("a packed file")
            }
        }
    }
}
fn main() {
    pack();
    // Reserve stack address space for nested VM calls without spawning a CLI thread.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let flag = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            "/STACK:536870912"
        } else {
            "-Wl,--stack,536870912"
        };
        println!("cargo:rustc-link-arg-bin=tai={flag}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rustc-link-arg-bin=tai=-Wl,-stack_size,0x20000000");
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
    // The linker counts the places of object files into the UUID of a program, unless it leaves
    // them out. A release has no debug information anyway, and others must get the same bytes.
    if env::var("PROFILE").as_deref() == Ok("release") {
        println!("cargo:rustc-link-arg-bin=tai=-Wl,-S");
    }
}
