use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str, source: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "adamantium-architecture-{name}-{}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Architecture'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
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
fn architecture_reports_dependencies_and_responsibilities_without_building() {
    let project = Project::new(
        "report",
        "fun valid(n:int) result:bool { result=n>0; } fun main(n:int) { var x=n; if n>0 && n<10 { print.newline(valid(x)); } if n>0 && n<10 { print.newline(x); } }",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .arg("architecture")
        .arg(&project.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("main:"));
    assert!(report.contains("calls: valid"));
    assert!(report.contains("repeated predicates=1"));
    assert!(report.contains("Separate processing from presentation"));
    assert!(!project.0.join("target").exists());
}

#[test]
fn architecture_preserves_native_branch_results_and_loop_updates() {
    let project = Project::new(
        "semantics",
        "fun main(n:int) { var i=n; while i>0 && i<10 && i!=5 { print.newline(i); i=i-1; } if n>0 && n<10 && n!=5 { print.newline(1); } else { print.newline(0); } }",
    );
    for backend in ["nasm", "c"] {
        fs::write(
            project.0.join("Adamantium.toml"),
            format!("[build]\nbackend='{backend}'\n"),
        )
        .unwrap();
        for level in ["-O0", "-O1", "-O2", "-O3", "-Os", "-Oz"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            for (n, expected) in [
                ("-1", "0\n"),
                ("0", "0\n"),
                ("3", "3\n2\n1\n1\n"),
                ("5", "0\n"),
                ("10", "0\n"),
            ] {
                let output = Command::new(project.0.join(if cfg!(windows) {
                    "target/Architecture.exe"
                } else {
                    "target/Architecture"
                }))
                .args(["--n", n])
                .output()
                .unwrap();
                assert!(output.status.success());
                assert_eq!(
                    String::from_utf8(output.stdout)
                        .unwrap()
                        .replace("\r\n", "\n"),
                    expected,
                    "{backend}, {level}, n={n}"
                );
            }
        }
    }
}
