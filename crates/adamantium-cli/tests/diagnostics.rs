use std::{fs, process::Command};

#[test]
fn invalid_access_and_imports_fail_before_codegen() {
    let root = std::env::temp_dir().join(format!("adamantium-diagnostics-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(root.join("project.toml"),"name = \"Diagnostics\"\nversion = \"1\"\ndescription = \"Diagnostic tests\"\nauthors = []\n").unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    for (source, message, exit_code) in [
        (
            "use missing:[value]; fun main() {}",
            "module 'missing' does not export 'value'",
            1,
        ),
        (
            "fun main() {\nvar a = 1;\na.unknown();\n}",
            "invalid access:",
            3,
        ),
        (
            "fun main() {\nvar a = 1;\nprint.newline(a[0]);\n}",
            "invalid access:",
            3,
        ),
    ] {
        fs::write(root.join("code/main.ad"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&root)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(exit_code), "{source}");
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("main.ad:") && stderr.contains(message),
            "{stderr}"
        );
        if source.contains("a.unknown()") {
            assert!(stderr.contains("main.ad:3:3"), "{stderr}");
        }
        assert!(!root.join("target").exists());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_and_circular_packed_modules_are_reported() {
    let root =
        std::env::temp_dir().join(format!("adamantium-module-errors-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Modules\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();

    fs::write(root.join("code/main.ad"), "pack missing; fun main() {}").unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("could not load module 'missing'"));

    fs::write(root.join("code/main.ad"), "pack a; fun main() {}").unwrap();
    fs::write(root.join("code/a.ad"), "pack b; fun a() r:None {}").unwrap();
    fs::write(root.join("code/b.ad"), "pack a; fun b() r:None {}").unwrap();
    let cycle = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(cycle.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&cycle.stderr).contains("circular pack dependency: a -> b -> a")
    );
    assert!(!root.join("target").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reports_multiple_syntax_errors_from_one_module_before_codegen() {
    let root =
        std::env::temp_dir().join(format!("adamantium-parser-recovery-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Recovery\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main() {\nvar first = ;\nif true { var nested += ; }\nvar final = ;\n}",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["check", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.matches("error[E110]").count(), 3, "{stderr}");
    assert!(stderr.contains("expected expression after '='"));
    assert!(stderr.contains("expected expression after '+='"));
    assert!(
        stderr.contains("aborting due to 3 previous errors"),
        "{stderr}"
    );
    assert!(!root.join("target").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn color_options_work_before_and_after_the_command() {
    for arguments in [
        vec!["--color", "never", "--help"],
        vec!["--help", "--color=auto"],
        vec!["--color=always", "--help"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn dependency_discovery_preserves_structured_lexical_diagnostics() {
    let root = std::env::temp_dir().join(format!("adamantium-lexical-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Lexical\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main() { print.newline(\"\\q\"); }",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--color", "never", "check"])
        .arg(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[E100]: unsupported string escape \\q"),
        "{stderr}"
    );
    assert!(stderr.contains("^^"), "{stderr}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn undefined_names_get_scope_aware_replacement_suggestions() {
    let root = std::env::temp_dir().join(format!("adamantium-typo-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Typo\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main() { var username = \"adam\"; print.newline(usernme); }",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--color", "never", "check"])
        .arg(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[E201]: cannot find value `usernme` in this scope"),
        "{stderr}"
    );
    assert!(
        stderr.contains("a variable with a similar name exists: `username` [MaybeIncorrect]"),
        "{stderr}"
    );
    assert!(stderr.contains("print.newline(username);"), "{stderr}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn string_initializer_missing_semicolon_gets_an_actual_edit() {
    let root = std::env::temp_dir().join(format!("adamantium-string-fix-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"StringFix\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main() { var username = \"adam\" }",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["check"])
        .arg(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("[MachineApplicable]"), "{stderr}");
    assert!(stderr.contains("var username = \"adam\"; }"), "{stderr}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_declarations_label_the_original_binding() {
    let root =
        std::env::temp_dir().join(format!("adamantium-duplicate-label-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Duplicate\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        root.join("code/main.ad"),
        "fun main() {\nvar x = 1;\nvar x = 2;\n}",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["check"])
        .arg(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[E202]"), "{stderr}");
    assert!(stderr.contains("first declared here"), "{stderr}");
    assert!(stderr.contains("--- first declared here"), "{stderr}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn forced_colors_include_successful_compilation_warnings() {
    let root =
        std::env::temp_dir().join(format!("adamantium-warning-color-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"Warning\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(root.join("code/main.ad"), "fun main() { var unused = 1; }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--color", "always", "check"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("\x1b[33m"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unused_variable_warnings_include_source_context() {
    let root =
        std::env::temp_dir().join(format!("adamantium-warning-source-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"WarningSource\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(root.join("code/main.ad"), "fun main() { var unused = 1; }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--color", "never", "check"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("warning[W002]"), "{stderr}");
    assert!(
        stderr.contains("1 | fun main() { var unused = 1; }"),
        "{stderr}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn imported_module_type_errors_keep_their_source_file() {
    let root = std::env::temp_dir().join(format!("adamantium-module-type-{}", std::process::id()));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(
        root.join("project.toml"),
        "name=\"ModuleType\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(root.join("code/main.ad"), "pack lib;\nfun main() {}").unwrap();
    fs::write(
        root.join("code/lib.ad"),
        "pub fun get() r:int { r = \"from lib\"; }",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["check"])
        .arg(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("lib.ad:1:27"), "{stderr}");
    assert!(
        stderr.contains("^^^^^^^^^^ expected `i32`, found `List[char]`"),
        "{stderr}"
    );
    fs::remove_dir_all(root).unwrap();
}
