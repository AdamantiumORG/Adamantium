use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

fn adamantium() -> Command {
    Command::new(env!("CARGO_BIN_EXE_adamantium"))
}

#[test]
fn help_and_version_are_available() {
    for argument in ["--help", "-h"] {
        let output = adamantium().arg(argument).output().unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("adamantium build [PROJECT_DIRECTORY]"));
        assert!(stdout.contains("adamantium check [PROJECT_DIRECTORY]"));
        assert!(stdout.contains("adamantium doctor [PROJECT_DIRECTORY]"));
        assert!(stdout.contains("adamantium run [PROJECT_DIRECTORY]"));
        assert!(stdout.contains("adamantium package prepare [PACKAGE_DIRECTORY]"));
        assert!(stdout.contains("adamantium init [PROJECT_DIRECTORY]"));
        assert!(stdout.contains("adamantium completions <bash|zsh|fish|powershell>"));
        assert!(stdout.contains("Examples:"));
    }

    let output = adamantium().arg("--version").output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("adamantium {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn package_prepare_generates_valid_release_assets() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-cli-package-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("adamantium_packet.toml"),
        "[package]\nname='Example'\nversion='2.1.0'\nabi='wasi-command-v1'\n",
    )
    .unwrap();
    fs::write(
        root.join("adamantium_packet.wasm"),
        wat::parse_str("(module (func (export \"_start\")))").unwrap(),
    )
    .unwrap();
    let output = adamantium()
        .args(["package", "prepare", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let release = root.join("target/package-release");
    for asset in [
        "adamantium_packet.wasm",
        "adamantium_packet.toml",
        "SHA256SUMS",
        "adamantium_packet.release.json",
    ] {
        assert!(release.join(asset).is_file(), "missing {asset}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn check_loads_a_local_wasm_package_through_pack_and_use() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-local-package-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::create_dir_all(root.join("local")).unwrap();
    fs::write(
        root.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='none'\n",
    )
    .unwrap();
    fs::write(
        root.join("project.toml"),
        "name='LocalPackageTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
    )
    .unwrap();
    fs::write(
        root.join("requirement.toml"),
        "[packages]\n\"./local/tools.wasm\" = \"ProjectTools\"\n",
    )
    .unwrap();
    fs::write(
        root.join("code/main.ad"),
        "pack ProjectTools;\nuse ProjectTools:ping;\nfun main() { var value=ping(); print.newline(value); }\n",
    )
    .unwrap();
    fs::write(
        root.join("local/tools.toml"),
        "[package]\nname='InternalName'\nversion='1.0.0'\nabi='wasi-command-v1'\n\n[functions.ping]\nparameters=[]\nresult='string'\n",
    )
    .unwrap();
    fs::write(
        root.join("local/tools.wasm"),
        wat::parse_str("(module (func (export \"_start\")))").unwrap(),
    )
    .unwrap();

    let output = adamantium()
        .args(["check", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!root.join("adamantium.lock").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn fmt_formats_source_ids_idempotently_and_keeps_project_valid() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-fmt-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=\"FmtProject\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\n").unwrap();
    let messy = "fun main(){var value=1+2;print.newline(value);}";
    fs::write(base.join("code/main.ad"), messy).unwrap();

    let output = adamantium()
        .args(["fmt", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let formatted = fs::read_to_string(base.join("code/main.ad")).unwrap();
    assert_eq!(
        formatted,
        "fun main() {\n    var value = 1 + 2;\n    print.newline(value);\n}\n"
    );

    let second = adamantium()
        .args(["fmt", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stdout).contains("Formatted 0 source file(s)"));

    let checked = adamantium()
        .args(["check", base.to_str().unwrap()])
        .env("ADAMANTIUM_NASM", "missing-nasm-for-fmt-test")
        .env("ADAMANTIUM_LINKER", "missing-linker-for-fmt-test")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn init_preserves_existing_sources_and_completions_cover_all_shells() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-cli-init-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(root.join("code/main.ad"), "fun main() {}\n").unwrap();
    let initialized = adamantium()
        .args(["init", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(initialized.status.success());
    assert_eq!(
        fs::read_to_string(root.join("code/main.ad")).unwrap(),
        "fun main() {}\n"
    );
    assert!(root.join("settings.toml").is_file());

    for shell in ["bash", "zsh", "fish", "powershell"] {
        let output = adamantium().args(["completions", shell]).output().unwrap();
        assert!(output.status.success(), "{shell}");
        let completion = String::from_utf8_lossy(&output.stdout);
        assert!(completion.contains("build"), "{shell}: {completion}");
        assert!(completion.contains("doctor"), "{shell}: {completion}");
    }
    let invalid = adamantium()
        .args(["completions", "unknown"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn doctor_reports_tools_and_invalid_project_configuration() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-cli-doctor-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("code")).unwrap();
    fs::write(root.join("project.toml"), "name = 7\n").unwrap();
    fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(root.join("code/main.ad"), "fun main() {}\n").unwrap();

    let output = adamantium()
        .args(["doctor", root.to_str().unwrap()])
        .env("ADAMANTIUM_NASM", "adamantium-doctor-missing-nasm")
        .env("ADAMANTIUM_CC", "adamantium-doctor-missing-cc")
        .env("ADAMANTIUM_LINKER", "adamantium-doctor-missing-linker")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Adamantium doctor"), "{stdout}");
    assert!(
        stdout.contains(
            if cfg!(target_arch = "x86_64")
                && std::env::var("ADAMANTIUM_BACKEND").as_deref() != Ok("c")
            {
                "[error] NASM:"
            } else {
                "[error] C compiler:"
            }
        ),
        "{stdout}"
    );
    assert!(stdout.contains("[error] linker:"), "{stdout}");
    assert!(
        stdout.contains("project or package configuration"),
        "{stdout}"
    );
    assert!(stdout.contains("help:"), "{stdout}");
    assert!(stdout.contains("blocking problem(s)"), "{stdout}");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn fmt_does_not_partially_write_a_project_when_a_later_file_is_invalid() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-fmt-atomic-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=\"FmtAtomic\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\n").unwrap();
    let valid_but_messy = "fun helper(){print.newline(1);}";
    fs::write(base.join("code/a.ad"), valid_but_messy).unwrap();
    fs::write(
        base.join("code/z.ad"),
        "fun broken() { print.newline(\"unterminated); }",
    )
    .unwrap();

    let output = adamantium()
        .args(["fmt", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(base.join("code/a.ad")).unwrap(),
        valid_but_messy
    );

    fs::remove_dir_all(base).unwrap();
}

#[test]
fn check_analyzes_projects_without_build_tools_or_artifacts() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-check-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=\"CheckedProject\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(base.join("code/main.ad"), "fun main() { var unused=1; }").unwrap();

    let output = adamantium()
        .args(["check", base.to_str().unwrap()])
        .env("ADAMANTIUM_NASM", "missing-nasm-for-check-test")
        .env("ADAMANTIUM_LINKER", "missing-linker-for-check-test")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Checked"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("warning[W002]"));
    assert!(!base.join("target").exists());

    fs::write(
        base.join("code/main.ad"),
        "fun main() { var value=\"wrong\":int; }",
    )
    .unwrap();
    let invalid = adamantium()
        .args(["check", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(stderr.contains("error[E300]"), "{stderr}");
    assert!(stderr.contains("main.ad"), "{stderr}");
    assert!(stderr.contains("1 | fun main()"), "{stderr}");
    assert!(stderr.contains("context: type checking"), "{stderr}");
    assert!(stderr.contains("help:"), "{stderr}");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn test_list_discovers_annotated_functions_without_building() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-test-list-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=\"Tests\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(
        base.join("code/main.ad"),
        "fun add(a:int,b:int) r:int { r=a+b; } fun main() {}",
    )
    .unwrap();
    fs::write(
        base.join("code/tests.ad"),
        "#[test]\nfun addition() { print.newline(add(2,2)); }\n\n#[test]\nfun empty() {}\n",
    )
    .unwrap();
    let output = adamantium()
        .args(["test", "list", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "addition\nempty\n");
    assert!(!base.join("target").exists());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn no_arguments_shows_help() {
    let output = adamantium().output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
}

#[test]
fn clean_and_clear_remove_only_project_targets() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-clean-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::create_dir(base.join("target")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=\"CleanProject\"\nversion=\"1.0.0\"\ndescription=\"\"\nauthors=[]\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\n").unwrap();
    fs::write(base.join("code/main.ad"), "fun main() {}").unwrap();
    fs::write(base.join("target/artifact.obj"), "generated").unwrap();
    fs::write(base.join("keep.txt"), "keep").unwrap();

    for command in ["clean", "clear"] {
        let output = adamantium()
            .args([command, base.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!base.join("target").exists());
        assert_eq!(fs::read_to_string(base.join("keep.txt")).unwrap(), "keep");
        if command == "clean" {
            fs::create_dir(base.join("target")).unwrap();
            fs::write(base.join("target/artifact.asm"), "generated").unwrap();
        }
    }
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn invalid_cli_arguments_are_rejected() {
    for arguments in [vec!["--unknown"], vec!["build", "one", "two"], vec!["new"]] {
        let output = adamantium().args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(64));
        assert!(String::from_utf8_lossy(&output.stderr).contains("use --help"));
    }
    let misspelled_build = String::from_utf8([98, 117, 105, 100].into()).unwrap(); // i cant put there what it means ): ; typos flag it as a typo (it is tho)
    let typo = adamantium().arg(misspelled_build).output().unwrap();
    assert_eq!(typo.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&typo.stderr).contains("Did you mean 'build'?"));
}

#[test]
fn global_output_options_and_exit_code_classes_are_stable() {
    let conflict = adamantium()
        .args(["--quiet", "--verbose", "--help"])
        .output()
        .unwrap();
    assert_eq!(conflict.status.code(), Some(64));

    let quiet = adamantium()
        .args(["--quiet", "--unknown"])
        .output()
        .unwrap();
    assert_eq!(quiet.status.code(), Some(64));
    assert!(quiet.stderr.is_empty());

    let no_color = adamantium()
        .args(["--no-color", "--unknown"])
        .output()
        .unwrap();
    assert_eq!(no_color.status.code(), Some(64));
    assert!(!no_color.stderr.contains(&0x1b));

    let verbose = adamantium()
        .args(["--verbose", "--version"])
        .output()
        .unwrap();
    assert!(verbose.status.success());
    assert!(String::from_utf8_lossy(&verbose.stderr).contains("Adamantium"));
}

#[test]
fn rejects_invalid_or_repeated_optimization_levels() {
    for arguments in [vec!["build", "-Ofast"], vec!["build", "-Os", "-O2"]] {
        let output = adamantium().args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("optimization"));
    }
}

#[test]
fn reports_multiple_independent_manifest_errors() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-multiple-errors-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(base.join("code")).unwrap();
    fs::write(
        base.join("project.toml"),
        "name=1\nversion=2\nauthors=\"wrong\"\n",
    )
    .unwrap();
    fs::write(base.join("requirement.toml"), "[packages]\nunknown=\"1\"\n").unwrap();
    fs::write(base.join("code/main.ad"), "fun main() {}").unwrap();
    let output = adamantium()
        .args(["check", base.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(4));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.matches("error[E400]").count(), 5, "{stderr}");
    assert!(stderr.contains("name must be a string"));
    assert!(stderr.contains("description must be a string"));
    assert!(stderr.contains("package source"));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn new_creates_a_complete_project_without_overwriting_it() {
    let base = std::env::temp_dir().join(format!(
        "adamantium-cli-new-{}-{}",
        std::process::id(),
        NEXT_PROJECT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&base).unwrap();
    let output = adamantium()
        .current_dir(&base)
        .args(["new", "MyProject"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let project = base.join("MyProject");
    for path in [
        "settings.toml",
        "requirement.toml",
        "code/main.ad",
        "target",
        ".gitignore",
    ] {
        assert!(project.join(path).exists(), "missing {path}");
    }
    assert!(
        fs::read_to_string(project.join(".gitignore"))
            .unwrap()
            .contains("/packages/")
    );
    assert!(
        fs::read_to_string(project.join("settings.toml"))
            .unwrap()
            .contains("name = \"MyProject\"")
    );
    let repeated = adamantium()
        .current_dir(&base)
        .args(["new", "MyProject"])
        .output()
        .unwrap();
    assert_eq!(repeated.status.code(), Some(1));
    fs::remove_dir_all(&base).unwrap();
}
