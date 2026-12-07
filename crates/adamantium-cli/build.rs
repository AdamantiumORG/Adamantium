use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-changed=../adamantium-runtime/src");
    println!("cargo:rerun-if-changed=../adamantium-types/src");
    println!("cargo:rerun-if-changed=../adamantium-ir/src");
    println!("cargo:rerun-if-changed=../adamantium-ir/Cargo.toml");
    println!("cargo:rerun-if-changed=../adamantium-types/Cargo.toml");
    println!("cargo:rerun-if-changed=../adamantium-stdlib/src");
    println!("cargo:rerun-if-changed=../adamantium-stdlib/Cargo.toml");
    println!("cargo:rerun-if-changed=../adamantium-runtime/Cargo.toml");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    println!("cargo:rustc-env=ADAMANTIUM_HOST_TARGET={target}");
    if !matches!(
        target.as_str(),
        "x86_64-pc-windows-msvc"
            | "x86_64-unknown-linux-gnu"
            | "x86_64-unknown-linux-musl"
            | "x86_64-apple-darwin"
            | "aarch64-pc-windows-msvc"
            | "aarch64-unknown-linux-gnu"
            | "aarch64-unknown-linux-musl"
            | "aarch64-apple-darwin"
    ) {
        fs::write(out.join("runtime.lib"), []).unwrap();
        fs::write(out.join("runtime-libraries.txt"), "").unwrap();
        fs::write(out.join("runtime-auxiliary-libraries.bin"), []).unwrap();
        return;
    }
    let runtime_target = out.join("runtime-build");
    let mut result = build_runtime(&target, &runtime_target);
    let mut libraries = native_libraries(&result.stderr);
    if result.status.success() && libraries.is_none() {
        let clean = Command::new(env::var_os("CARGO").unwrap())
            .args([
                "clean",
                "--manifest-path",
                "../adamantium-runtime/Cargo.toml",
                "--target-dir",
            ])
            .arg(&runtime_target)
            .output()
            .expect("could not clean the cached Adamantium runtime");
        assert!(clean.status.success(), "runtime cache cleanup failed");
        result = build_runtime(&target, &runtime_target);
        libraries = native_libraries(&result.stderr);
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "runtime build failed:\n{stderr}");
    let libraries = libraries.expect("rustc did not report runtime system libraries");
    let libraries = if target.ends_with("-musl") {
        libraries
            .split_whitespace()
            .map(|name| {
                if name == "-lunwind" {
                    "libunwind.a"
                } else {
                    name
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        libraries
    };
    let library = if target.ends_with("pc-windows-msvc") {
        "adamantium_runtime.lib"
    } else {
        "libadamantium_runtime.a"
    };
    fs::copy(
        runtime_target.join(&target).join("release").join(library),
        out.join("runtime.lib"),
    )
    .unwrap();
    fs::write(out.join("runtime-libraries.txt"), &libraries).unwrap();
    embed_auxiliary_libraries(&out, &libraries, &target);
}

fn embed_auxiliary_libraries(out: &Path, libraries: &str, target: &str) {
    let mut bundle = Vec::new();
    for name in libraries.split_whitespace().filter(|name| {
        (name.starts_with("windows.") && name.ends_with(".lib")) || *name == "libunwind.a"
    }) {
        let path = if name == "libunwind.a" {
            let result = Command::new(env::var_os("RUSTC").unwrap())
                .args(["--print", "target-libdir", "--target", target])
                .output()
                .expect("could not find Rust target libraries");
            assert!(
                result.status.success(),
                "could not find Rust target libraries"
            );
            Some(
                PathBuf::from(String::from_utf8(result.stdout).unwrap().trim())
                    .join("self-contained")
                    .join(name),
            )
        } else {
            find_cargo_registry_file(name, target)
        }
        .unwrap_or_else(|| panic!("could not find Rust runtime import library {name}"));
        let bytes = fs::read(path).unwrap();
        let name = name.as_bytes();
        bundle.extend_from_slice(&(name.len() as u32).to_le_bytes());
        bundle.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        bundle.extend_from_slice(name);
        bundle.extend_from_slice(&bytes);
    }
    fs::write(out.join("runtime-auxiliary-libraries.bin"), bundle).unwrap();
}

fn find_cargo_registry_file(name: &str, target: &str) -> Option<PathBuf> {
    let package_prefix = match target {
        "x86_64-pc-windows-msvc" => "windows_x86_64_msvc-",
        "aarch64-pc-windows-msvc" => "windows_aarch64_msvc-",
        "i686-pc-windows-msvc" => "windows_i686_msvc-",
        _ => return None,
    };
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".cargo")))
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))?;
    let sources = cargo_home.join("registry/src");
    for registry in fs::read_dir(sources).ok()?.flatten() {
        for package in fs::read_dir(registry.path()).ok()?.flatten() {
            if !package
                .file_name()
                .to_string_lossy()
                .starts_with(package_prefix)
            {
                continue;
            }
            let candidate = package.path().join("lib").join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn build_runtime(target: &str, runtime_target: &Path) -> std::process::Output {
    Command::new(env::var_os("CARGO").unwrap())
        .args([
            "rustc",
            "--manifest-path",
            "../adamantium-runtime/Cargo.toml",
            "--release",
            "--locked",
            "--target",
            target,
            "--target-dir",
        ])
        .arg(runtime_target)
        .args(["--", "--print=native-static-libs"])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .output()
        .expect("could not build the Adamantium runtime")
}

fn native_libraries(stderr: &[u8]) -> Option<String> {
    let stderr = strip_ansi(&String::from_utf8_lossy(stderr));
    stderr
        .lines()
        .find_map(|line| {
            line.split_once("native-static-libs: ")
                .map(|(_, value)| value)
        })
        .map(str::trim)
        .map(str::to_owned)
}

fn strip_ansi(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' && characters.peek() == Some(&'[') {
            characters.next();
            for part in characters.by_ref() {
                if ('@'..='~').contains(&part) {
                    break;
                }
            }
        } else {
            result.push(character);
        }
    }
    result
}
