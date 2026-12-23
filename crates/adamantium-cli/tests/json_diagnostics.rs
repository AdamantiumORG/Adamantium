use std::{fs, process::Command};

#[test]
fn json_diagnostics_preserve_suggestions_and_omit_terminal_text() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-json-diagnostics-{}",
        std::process::id()
    ));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name='JsonDiagnostics'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    for (source, code) in [
        ("fun main() { print.newline(1) }", "E111"),
        ("fun main() { print.newline(missing); }", "E201"),
    ] {
        fs::write(root.join("code/main.ad"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["--color=always", "--message-format=json", "check"])
            .arg(&root)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stderr.contains('\u{1b}'), "{stderr}");
        let reports = stderr
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(reports.len(), 1, "{stderr}");
        assert_eq!(reports[0]["code"], code);
        assert_eq!(reports[0]["type"], "diagnostic");
        assert!(reports[0]["file"].as_str().unwrap().ends_with("main.ad"));
        if code == "E111" {
            assert_eq!(
                reports[0]["suggestions"][0]["applicability"],
                "MachineApplicable"
            );
            assert_eq!(reports[0]["suggestions"][0]["edits"][0]["replacement"], ";");
        }
    }
    let missing = root.join("absent");
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--message-format=json", "check"])
        .arg(missing)
        .output()
        .unwrap();
    assert!(!output.status.success());
    for line in String::from_utf8(output.stderr).unwrap().lines() {
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(line).unwrap()["type"],
            "diagnostic"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
