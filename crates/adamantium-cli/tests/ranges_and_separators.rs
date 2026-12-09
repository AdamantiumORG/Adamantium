use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        let root = std::env::temp_dir().join(format!("adamantium-ranges-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Ranges'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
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
fn ranges_and_separators_run_on_both_backends_at_all_optimization_levels() {
    let source = r#"
fun bound() result:int { print.newline(42); result=3; }
fun main() {
    print.newline(1_000 + 1_000_000 + 1_000_000_000);
    print.newline(2_55:u8); print.newline(1_27:i8); print.newline(65_535:u16);
    print.newline(4_294_967_295:u32); print.newline(18_446_744_073_709_551_615:u64);
    print.newline(2_147_483_647:i32); print.newline(32_767:i16); print.newline(9_223_372_036_854_775_807:i64);
    var count=0;
    for i in 4..4 { count=count+100; }
    for i in 4..=3 { count=count+100; }
    for i in 4..=4 { count=count+i; }
    for i in 0..3 { count=count+i; }
    for i in 0..=3 { count=count+i; }
    print.newline(count);
    var total=0;
    for i in 0..=2 { for j in 0..=2 { if j==1 { continue; } total=total+i+j; } }
    print.newline(total);
    for i in 0..=10 { if i==3 { break; } print.newline(i); }
    var i=99;
    for i in 0..1 { print.newline(i); }
    print.newline(i);
    for i in 2..=bound() { print.newline(i); }
    for i in (255:u8)..=(255:u8) { print.newline(i); continue; }
    for i in (2147483647:int)..=(2147483647:int) { print.newline(i); }
    for i in (18446744073709551615:u64)..=(18446744073709551615:u64) { print.newline(i); }
    var million=0;
    for i in 0..1_000_000 { million=million+1; }
    print.newline(million);
}
"#;
    let formatted = adamantium_fmt::format_source(source).unwrap();
    let project = Project::new(&formatted);
    let mut backends = vec!["c"];
    if cfg!(target_arch = "x86_64")
        && Command::new("nasm")
            .arg("-v")
            .output()
            .is_ok_and(|output| output.status.success())
    {
        backends.push("nasm");
    }
    for backend in backends {
        for level in ["-O0", "-O1", "-O2", "-O3", "-Os", "-Oz"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .env("ADAMANTIUM_BACKEND", backend)
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Ranges.exe"
            } else {
                "target/Ranges"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
                "1001001000\n255\n127\n65535\n4294967295\n18446744073709551615\n2147483647\n32767\n9223372036854775807\n13\n12\n0\n1\n2\n0\n99\n42\n2\n3\n255\n2147483647\n18446744073709551615\n1000000\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
fn rejects_malformed_separators_and_out_of_scope_loop_variables() {
    for literal in ["1_", "1__0", "1_e3", "1_.0", "1e_3"] {
        assert!(
            adamantium_cli::diagnose_input(&format!("fun main() {{ var n={literal}; }}"), false)
                .is_err(),
            "{literal}"
        );
    }
    for range in ["0..3", "0..=3"] {
        assert!(
            adamantium_cli::diagnose_input(
                &format!("fun main() {{ for i in {range} {{}} print.newline(i); }}"),
                false
            )
            .is_err()
        );
    }
}
