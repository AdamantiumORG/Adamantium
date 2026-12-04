#![cfg(target_os = "linux")]

use std::{fs, process::Command};

#[test]
#[ignore = "requires NASM and a C linker"]
fn test_runner_collects_parallel_results_and_stops_after_failure() {
    let root = std::env::temp_dir().join(format!("adamantium-linux-runner-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name='LinuxRunner'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(root.join("code/main.ad"), "fun main() {}").unwrap();
    for (directives, first, second, summary) in [
        (
            "&TestsFile:Parallel[2]",
            "true",
            "true",
            "2 passed; 0 failed",
        ),
        (
            "&TestsFile:Parallel[2]",
            "false",
            "true",
            "1 passed; 1 failed",
        ),
        (
            "&TestsFile:Parallel[2]\n&TestsFile:StopOnFailed",
            "false",
            "true",
            "0 passed; 1 failed",
        ),
    ] {
        fs::write(
            root.join("code/tests.ad"),
            format!("{directives}\n#[test]\nfun first() {{ assert({first}); }}\n#[test]\nfun second() {{ assert({second}); }}\n"),
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["test", "run"])
            .arg(&root)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(i32::from(first == "false")),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains(summary), "{stdout}");
        if directives.contains("StopOnFailed") {
            assert!(stdout.contains("1 test(s) not run"), "{stdout}");
            assert!(!stdout.contains("test second ..."), "{stdout}");
        } else {
            assert!(stdout.contains("test second ... ok"), "{stdout}");
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires NASM and a C linker"]
fn builds_and_runs_linux_x86_64_executable() {
    assert_eq!(std::env::consts::ARCH, "x86_64");
    let root = std::env::temp_dir().join(format!("adamantium-linux-native-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"LinuxNative\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main(value:int) { var result=value*2; print.newline(result); }",
    )
    .unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let executable = root.join("target/LinuxNative");
    let output = Command::new(executable)
        .args(["--value", "21"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"42\r\n");

    fs::write(root.join("code/main.ad"), "fun main() { exit(code=23); }").unwrap();
    let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let output = Command::new(root.join("target/LinuxNative"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(target_arch = "x86_64")]
#[test]
#[ignore = "requires NASM, a C linker, and prlimit"]
fn optimized_native_programs_preserve_returns_arguments_and_live_optional_aliases() {
    let root = std::env::temp_dir().join(format!("adamantium-p1-native-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name='P1Native'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        r#"
class Child(pub value:int) { fun __new__() {} }
class Options(pub &text:string, pub &wide:f128, pub &child:Child) { fun __new__() {} }
fun early() result:int { result=1; return result; print.newline(99); }
fun main(number:int, $text:string) {
    var saved=11;
    var surviving=saved.as_variable;
    if true { var surviving=22; saved.remove; print.newline(surviving); }
    print.newline(surviving);
    print.newline(early());
    print.newline(number);
    var first=Options(text="kept",wide=0.0:f128,child=Child(value=7));
    var alias=first;
    var list=List[first,alias];
    var i=0;
    while i<100000 {
        var discarded=Options(text="temporary"+" text",wide=1.25:f128,child=Child(value=i));
        i=i+1;
    }
    print.newline(alias.text);
    print.newline(list[0].text);
    print.newline(first.wide);
    print.newline(first.child.value);
    print.newline(text);
}
"#,
    )
    .unwrap();
    for level in ["-O0", "-O1", "-O2", "-Os"] {
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&root)
            .arg(level)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{level}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let executable = root.join("target/P1Native");
        let output = Command::new("prlimit")
            .args(["--as=33554432", "--"])
            .arg(&executable)
            .args(["--number", "42"])
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(0),
            "{level}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.stdout, b"22\r\n11\r\n1\r\n42\r\nkept\r\nkept\r\n0\r\n7\r\nNone\r\n",
            "{level}"
        );
        for arguments in [
            vec![],
            vec!["--number"],
            vec!["--number", "--text", "hello"],
        ] {
            let missing = Command::new(&executable).args(arguments).output().unwrap();
            assert_eq!(missing.status.code(), Some(2), "{level}");
            assert!(missing.stdout.is_empty());
            assert!(String::from_utf8_lossy(&missing.stderr).contains("missing required argument"));
        }
        let text = Command::new(&executable)
            .args(["--number", "42", "--text", "hello"])
            .output()
            .unwrap();
        assert!(
            text.status.success(),
            "{level}: {}",
            String::from_utf8_lossy(&text.stderr)
        );
        assert!(text.stdout.ends_with(b"hello\r\n"));
    }
    fs::remove_dir_all(root).unwrap();
}
