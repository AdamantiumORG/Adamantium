#![cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]

use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn native_and_runtime_backends_produce_identical_output() {
    let root = std::env::temp_dir().join(format!("adamantium-standalone-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name='Standalone'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
    let executable = root.join(if cfg!(windows) {
        "target/Standalone.exe"
    } else {
        "target/Standalone"
    });
    for (body, expected, status) in [
        (r#"print.newline("Hello world!");"#, "Hello world!\r\n", 0),
        (r#"print.sameline("a"); print.newline("b");"#, "ab\r\n", 0),
        (r#"print.sameline(""); print.newline("");"#, "\r\n", 0),
        ("print.newline(\"界🦀\");", "界🦀\r\n", 0),
        (r#"print.newline("a\nb\0");"#, "a\nb\0\r\n", 0),
        ("exit(code=23);", "", 23),
        (r#"var x="value"; print.newline(x);"#, "value\r\n", 0),
    ] {
        fs::write(
            root.join("code/main.ad"),
            format!("fun main() {{ {body} }}"),
        )
        .unwrap();
        let mut baseline = None;
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&root)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", "nasm")
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(&executable).output().unwrap();
            assert_eq!(output.status.code(), Some(status));
            assert_eq!(output.stdout, expected.as_bytes());
            if status == 0 && cfg!(target_os = "linux") {
                let failed_write = Command::new(&executable)
                    .stdout(
                        fs::OpenOptions::new()
                            .write(true)
                            .open("/dev/full")
                            .unwrap(),
                    )
                    .output()
                    .unwrap();
                assert_eq!(failed_write.status.code(), Some(2));
            }
            let observed = (output.status.code(), output.stdout, output.stderr);
            if let Some(baseline) = &baseline {
                assert_eq!(&observed, baseline);
                let assembly = fs::read_to_string(root.join("target/Standalone.asm")).unwrap();
                assert_eq!(
                    !assembly.contains("ad_cli_main:"),
                    !body.starts_with("var "),
                    "{assembly}"
                );
            } else {
                baseline = Some(observed);
            }
        }
    }
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
    for (source, arguments, input) in [
        (
            "fun main(name:string) { print.newline(name); }",
            vec!["--name", "Ada"],
            "",
        ),
        (
            "fun main() { var x=input(); print.newline(x); }",
            vec![],
            "hello\n",
        ),
        (
            "fun main() { var x=try { panic(\"error\"); }; print.newline(x); }",
            vec![],
            "",
        ),
        (
            "fun main(count:int) { var xs=List[count]; print.newline(xs[0]); }",
            vec!["--count", "7"],
            "",
        ),
    ] {
        fs::write(root.join("code/main.ad"), source).unwrap();
        let mut baseline = None;
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&root)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", "nasm")
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let assembly = fs::read_to_string(root.join("target/Standalone.asm")).unwrap();
            assert!(!!assembly.contains("ad_cli_main:"));
            assert!(assembly.contains(if cfg!(windows) {
                "call ad_gc_enter"
            } else {
                "call ad_linux_gc_enter"
            }));
            let mut child = Command::new(&executable)
                .args(&arguments)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            let observed = (output.stdout, output.stderr);
            if let Some(baseline) = &baseline {
                assert_eq!(&observed, baseline);
            } else {
                baseline = Some(observed);
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
}
