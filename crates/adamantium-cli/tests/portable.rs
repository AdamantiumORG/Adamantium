use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str, source: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("adamantium-portable-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Portable'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(root.join("code/main.ad"), source).unwrap();
        Self(root)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cross_compiles_language_to_each_target_object_format() {
    let project = Project::new(
        "objects",
        r#"fun twice(a:int) r:int { r=a*2; } fun main() { var text=input("Name: "); print.newline(text); var items=List[2,3]; for item in items { print.newline(twice(item)); } }"#,
    );
    for (triple, extension, magic, machine_offset, machine) in [
        (
            "aarch64-unknown-linux-gnu",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\xb7\x00"[..],
        ),
        (
            "aarch64-pc-windows-msvc",
            "obj",
            &b"\x64\xaa"[..],
            0,
            &b"\x64\xaa"[..],
        ),
        (
            "aarch64-apple-darwin",
            "o",
            &b"\xcf\xfa\xed\xfe"[..],
            4,
            &b"\x0c\x00\x00\x01"[..],
        ),
        (
            "x86_64-unknown-linux-gnu",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\x3e\x00"[..],
        ),
        (
            "aarch64-unknown-linux-musl",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\xb7\x00"[..],
        ),
        (
            "x86_64-unknown-linux-musl",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\x3e\x00"[..],
        ),
        (
            "x86_64-pc-windows-msvc",
            "obj",
            &b"\x64\x86"[..],
            0,
            &b"\x64\x86"[..],
        ),
        (
            "x86_64-apple-darwin",
            "o",
            &b"\xcf\xfa\xed\xfe"[..],
            4,
            &b"\x07\x00\x00\x01"[..],
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_NASM", "adamantium-no-nasm-installed")
            .args([
                "build",
                project.0.to_str().unwrap(),
                "--target",
                triple,
                "--emit",
                "object",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{triple}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(
            project
                .0
                .join(format!("target/{triple}/Portable.{extension}")),
        )
        .unwrap();
        assert!(bytes.starts_with(magic), "wrong container for {triple}");
        assert_eq!(
            &bytes[machine_offset..machine_offset + machine.len()],
            machine,
            "wrong machine for {triple}"
        );
    }
}

#[test]
fn rejects_unknown_targets_before_invoking_tools() {
    let project = Project::new("unknown", "fun main() {}");
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args([
            "build",
            project.0.to_str().unwrap(),
            "--target",
            "not-a-target",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported target"));
}

#[test]
fn portable_strings_arguments_and_errors_preserve_runtime_behavior() {
    let project = Project::new(
        "runtime",
        r#"
fun main(number:int) {
    print.newline("");
    print.newline("żółw 🦀");
    print.newline(number);
    var failed=try { var items=List[1,2]; print.newline(items[3]); };
    print.newline(failed);
    print.newline("continued");
}
"#,
    );
    for level in ["-O0", "-O1", "-O2", "-Os"] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_BACKEND", "c")
            .args(["build", project.0.to_str().unwrap(), level])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{level}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let executable = project.0.join(if cfg!(windows) {
            "target/Portable.exe"
        } else {
            "target/Portable"
        });
        let result = Command::new(&executable)
            .args(["--number", "42"])
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout),
            "\r\nżółw 🦀\r\n42\r\nAdamantium runtime error at line 6: List index 3 is out of bounds for length 2\r\ncontinued\r\n"
        );
        let missing = Command::new(&executable).output().unwrap();
        assert_eq!(missing.status.code(), Some(2));
    }
}

#[test]
#[cfg(target_os = "linux")]
fn portable_reuses_temporary_storage_between_statements() {
    let source = format!(
        "fun main() {{ var total=0; {} print.newline(total); }}",
        "total=total+1;".repeat(2000)
    );
    let project = Project::new("stack", &source);
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_BACKEND", "c")
        .args(["build", project.0.to_str().unwrap(), "-O0"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let result = Command::new("prlimit")
        .args(["--stack=131072", "--"])
        .arg(project.0.join("target/Portable"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"2000\r\n");
}

#[test]
fn portable_executable_keeps_wasm_packages_after_source_is_removed() {
    let project = Project::new(
        "package",
        "pack ProjectTools; use ProjectTools:ping; fun main() { print.newline(ping()); }",
    );
    fs::create_dir_all(project.0.join("local")).unwrap();
    fs::write(
        project.0.join("requirement.toml"),
        "[packages]\n\"./local/tools.wasm\" = \"ProjectTools\"\n",
    )
    .unwrap();
    fs::write(project.0.join("local/tools.toml"),"[package]\nname='InternalName'\nversion='1.0.0'\nabi='wasi-command-v1'\n[functions.ping]\nparameters=[]\nresult='string'\n").unwrap();
    fs::write(
        project.0.join("local/tools.wasm"),
        wat::parse_str("(module (func (export \"_start\")))").unwrap(),
    )
    .unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_BACKEND", "c")
        .args(["build", project.0.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::remove_dir_all(project.0.join("local")).unwrap();
    let result = Command::new(project.0.join(if cfg!(windows) {
        "target/Portable.exe"
    } else {
        "target/Portable"
    }))
    .current_dir(std::env::temp_dir())
    .output()
    .unwrap();
    assert_eq!(
        result.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"\r\n");
}

#[test]
fn emits_c_without_native_tools_and_builds_explicit_host_executable() {
    let project = Project::new("explicit", "fun main() { print.newline(42); }");
    let triple = if cfg!(target_os = "windows") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-apple-darwin"
        }
    } else if cfg!(target_env = "musl") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-unknown-linux-musl"
        } else {
            "x86_64-unknown-linux-musl"
        }
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let emitted = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_CC", "no-c-compiler-installed")
        .args([
            "build",
            project.0.to_str().unwrap(),
            "--target",
            triple,
            "--emit",
            "c",
        ])
        .output()
        .unwrap();
    assert!(
        emitted.status.success(),
        "{}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    assert!(
        project
            .0
            .join(format!("target/{triple}/Portable.c"))
            .is_file()
    );
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", project.0.to_str().unwrap(), "--target", triple])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let output = Command::new(project.0.join(format!(
        "target/{triple}/Portable{}",
        if cfg!(windows) { ".exe" } else { "" }
    )))
    .output()
    .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"42\r\n");
}

#[test]
fn cross_linking_requires_a_target_runtime_instead_of_using_the_host_runtime() {
    let project = Project::new("runtime-guard", "fun main() {}");
    let triple = if cfg!(target_os = "windows") {
        "aarch64-unknown-linux-gnu"
    } else {
        "aarch64-pc-windows-msvc"
    };
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env_remove("ADAMANTIUM_RUNTIME")
        .args(["build", project.0.to_str().unwrap(), "--target", triple])
        .output()
        .unwrap();
    assert!(!built.status.success());
    assert!(
        String::from_utf8_lossy(&built.stderr).contains("ADAMANTIUM_RUNTIME"),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn console_input_and_std_io_run_on_both_backends() {
    use std::{io::Write, process::Stdio};
    let project = Project::new(
        "console-input",
        r#"
pack std/io;
use std/io:[read_line,read,write,writeln];
fun main() {
    var first=input("Name: ");
    var second=read_line();
    var third=read("Next: ");
    write(first);
    writeln(second);
    print.newline(third);
    print.newline(input());
    print.newline(input());
}
"#,
    );
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let mut child = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all("Żółw  \r\n\nhello\nlast".as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                "Name: Next: Żółw  \r\nhello\r\nlast\r\n\r\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn input_errors_can_be_handled_with_try() {
    use std::{io::Write, process::Stdio};
    let project = Project::new(
        "console-errors",
        r#"fun main() {
        var error=try { var line=input(); };
        if error != None { print.newline("caught"); }
        print.newline("done");
    }"#,
    );
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&project.0)
            .env("ADAMANTIUM_BACKEND", backend)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let mut child = Command::new(project.0.join(if cfg!(windows) {
            "target/Portable.exe"
        } else {
            "target/Portable"
        }))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        child.stdin.take().unwrap().write_all(b"\xff\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"caught\r\ndone\r\n", "{backend}");
        assert!(output.stderr.is_empty());
    }
}
