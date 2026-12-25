#![cfg(target_os = "linux")]

use std::{fs, process::Command};

#[test]
#[ignore = "requires NASM and a C linker"]
fn test_runner_collects_parallel_results_and_stops_after_failure() {
    let root = std::env::temp_dir().join(format!("adamantium-linux-runner-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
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
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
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
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
    fs::write(
        root.join("project.toml"),
        "name='P1Native'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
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

#[test]
#[ignore = "requires NASM and a C linker"]
fn native_ranges_preserve_boundaries_control_flow_and_checked_addition() {
    let root =
        std::env::temp_dir().join(format!("adamantium-native-ranges-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
    fs::write(
        root.join("project.toml"),
        "name='NativeRanges'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    let mut source = String::from(
        "fun main() { var sum=0:i64; for i in 0:i64..1_000_000:i64 { sum=sum+i; } print.newline(sum); var total=0; for i in 0..4 { for j in 0..4 { if j==1 { continue; } if j==3 { break; } total=total+i+j; } } print.newline(total); var i=42; for i in 3..1 { print.newline(999); } for i in 3..=1 { print.newline(999); } for i in 1..1 { print.newline(999); } print.newline(i); for i in 1..=1 { print.newline(i); } ",
    );
    let mut expected = String::from("499999500000\r\n20\r\n42\r\n1\r\n");
    for (ty, low, high) in [
        ("i8", "126", "127"),
        ("i16", "32766", "32767"),
        ("i32", "2147483646", "2147483647"),
        ("i64", "9223372036854775806", "9223372036854775807"),
        ("u8", "254", "255"),
        ("u16", "65534", "65535"),
        ("u32", "4294967294", "4294967295"),
        ("u64", "18446744073709551614", "18446744073709551615"),
    ] {
        source.push_str(&format!("for i in {low}:{ty}..={high}:{ty} {{ print.newline(i); continue; }} for i in {low}:{ty}..{high}:{ty} {{ print.newline(i); }} "));
        expected.push_str(&format!("{low}\r\n{high}\r\n{low}\r\n"));
    }
    source.push_str("for i in -2:i8..=0:i8 { print.newline(i); } var live=List[42]; for i in 0..4096 { var garbage=List[i]; } print.newline(live[0]); for i in 1:i64..endpoint() { print.newline(i); } } fun endpoint() r:i64 { print.newline(7); r=3:i64; }");
    expected.push_str("-2\r\n-1\r\n0\r\n42\r\n7\r\n1\r\n2\r\n");
    for mode in ["none", "normal"] {
        fs::write(
            root.join("Adamantium.toml"),
            format!("[profile.dev]\ngarbage-collector='{mode}'\n"),
        )
        .unwrap();
        for level in ["-O0", "-O2"] {
            fs::write(root.join("code/main.ad"), &source).unwrap();
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", root.to_str().unwrap(), level])
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(root.join("target/NativeRanges"))
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                expected,
                "{mode} {level}"
            );
        }
    }
    // Use parameters to keep the arithmetic observable and out of constant folding.
    for (ty, max) in [
        ("i8", "127"),
        ("i16", "32767"),
        ("i32", "2147483647"),
        ("i64", "9223372036854775807"),
        ("u8", "255"),
        ("u16", "65535"),
        ("u32", "4294967295"),
        ("u64", "18446744073709551615"),
    ] {
        fs::write(
            root.join("code/main.ad"),
            format!("fun main(a:{ty}, b:{ty}) {{ print.newline(a+b); }}"),
        )
        .unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["build", root.to_str().unwrap(), "-O0"])
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = |a: &str, b: &str| {
            Command::new(root.join("target/NativeRanges"))
                .args(["--a", a, "--b", b])
                .output()
                .unwrap()
        };
        let valid = run("1", "2");
        assert!(valid.status.success());
        assert_eq!(valid.stdout, b"3\r\n");
        if ty.starts_with('i') {
            let negative = run("-1", "1");
            assert!(negative.status.success());
            assert_eq!(negative.stdout, b"0\r\n");
        }
        let overflow = run(max, "1");
        assert_eq!(overflow.status.code(), Some(2), "{ty}");
        assert!(
            String::from_utf8_lossy(&overflow.stderr).contains("outside the range"),
            "{ty}: {}",
            String::from_utf8_lossy(&overflow.stderr)
        );
    }
    fs::remove_dir_all(root).unwrap();
}
