//! Diagnostic UI tests. Run `ADAMANTIUM_BLESS=1 cargo test -p adamantium-cli --test ui`
//! to explicitly regenerate snapshots, then review the changes.
use std::{fs, path::Path, process::Command};

fn check(project: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["--color", "never", "check"])
        .arg(project)
        .output()
        .unwrap()
}

fn snapshot(path: &Path, actual: &str) {
    if std::env::var_os("ADAMANTIUM_BLESS").as_deref() == Some(std::ffi::OsStr::new("1")) {
        fs::write(path, actual).unwrap();
    }
    let expected = fs::read_to_string(path)
        .unwrap_or_else(|error| {
            panic!(
                "{}: {error}; regenerate explicitly with ADAMANTIUM_BLESS=1",
                path.display()
            )
        })
        .replace("\r\n", "\n");
    if expected != actual {
        let expected_lines = expected.lines().collect::<Vec<_>>();
        let actual_lines = actual.lines().collect::<Vec<_>>();
        let mut diff = String::new();
        for index in 0..expected_lines.len().max(actual_lines.len()) {
            let old = expected_lines.get(index).copied().unwrap_or("<missing>");
            let new = actual_lines.get(index).copied().unwrap_or("<missing>");
            if old != new {
                diff.push_str(&format!("line {}:\n- {old}\n+ {new}\n", index + 1));
            }
        }
        panic!(
            "{} snapshot mismatch:\n{diff}\nRegenerate explicitly with ADAMANTIUM_BLESS=1",
            path.display()
        );
    }
}

#[test]
fn diagnostic_ui_snapshots_annotations_and_fixes() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ui");
    let mut cases = fs::read_dir(fixtures)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    cases.sort();
    for case in cases {
        let source = fs::read_to_string(case.join("input.ad"))
            .unwrap()
            .replace("\r\n", "\n");
        let project = std::env::temp_dir().join(format!(
            "adamantium-ui-{}-{}",
            std::process::id(),
            case.file_name().unwrap().to_string_lossy()
        ));
        fs::create_dir_all(project.join("code")).unwrap();
        let project = project.canonicalize().unwrap();
        fs::write(
            project.join("project.toml"),
            "name=\"UI\"\nversion=\"1\"\ndescription=\"\"\nauthors=[]\n",
        )
        .unwrap();
        fs::write(project.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(project.join("code/main.ad"), &source).unwrap();
        let result = check(&project);
        assert_eq!(
            result.status.success(),
            source.contains("//@ check-pass"),
            "unexpected compilation status in {}",
            case.display()
        );
        let stderr = String::from_utf8(result.stderr)
            .unwrap()
            .replace("\r\n", "\n")
            .replace(
                project.join("code/main.ad").to_str().unwrap(),
                "$DIR/code/main.ad",
            );
        snapshot(&case.join("expected.stderr"), &stderr);
        snapshot(
            &case.join("expected.stdout"),
            &String::from_utf8(result.stdout)
                .unwrap()
                .replace(project.to_str().unwrap(), "$DIR"),
        );
        let diagnostics = match adamantium_cli::diagnose_input(&source, false) {
            Ok(warnings) => warnings,
            Err(failure) => failure.diagnostics,
        };
        let mut expected_errors = 0;
        let mut metadata = String::new();
        for diagnostic in &diagnostics {
            metadata.push_str(&format!(
                "{:?} {} {}..{} {}\n",
                diagnostic.severity,
                diagnostic.code,
                diagnostic.span().start,
                diagnostic.span().end,
                diagnostic.message
            ));
            for suggestion in &diagnostic.suggestions {
                metadata.push_str(&format!(
                    "  {:?}: {}\n",
                    suggestion.applicability, suggestion.message
                ));
                for edit in &suggestion.edits {
                    metadata.push_str(&format!(
                        "    {}..{} => {:?}\n",
                        edit.span.start, edit.span.end, edit.replacement
                    ));
                }
            }
        }
        snapshot(&case.join("expected.diagnostics"), &metadata);
        for (index, line) in source.lines().enumerate() {
            let Some((_, annotation)) = line.split_once("//~") else {
                continue;
            };
            let (target, annotation) = if let Some(annotation) = annotation.strip_prefix('^') {
                (index, annotation)
            } else {
                (index + 1, annotation)
            };
            let (kind, message) = annotation
                .trim()
                .split_once(' ')
                .expect("annotation requires a message");
            if kind == "ERROR" {
                expected_errors += 1;
            }
            assert!(
                diagnostics.iter().any(|diagnostic| {
                    let line = source[..diagnostic.span().start as usize]
                        .bytes()
                        .filter(|b| *b == b'\n')
                        .count()
                        + 1;
                    if line != target {
                        return false;
                    }
                    match kind {
                        "ERROR" => {
                            diagnostic.severity == adamantium_diagnostics::Severity::Error
                                && diagnostic.message == message
                        }
                        "WARNING" => {
                            diagnostic.severity == adamantium_diagnostics::Severity::Warning
                                && diagnostic.message == message
                        }
                        "NOTE" => diagnostic.notes.iter().any(|note| note == message),
                        "HELP" => diagnostic.help.as_deref() == Some(message),
                        "SUGGESTION" => diagnostic
                            .suggestions
                            .iter()
                            .any(|suggestion| suggestion.message == message),
                        _ => panic!("unknown annotation kind {kind}"),
                    }
                }),
                "{}:{target}: missing {kind} {message}",
                case.display()
            );
        }
        if source.contains("//~") {
            assert_eq!(
                diagnostics
                    .iter()
                    .filter(|d| d.severity == adamantium_diagnostics::Severity::Error)
                    .count(),
                expected_errors,
                "unexpected diagnostic in {}",
                case.display()
            );
        }
        if source.contains("//@ run-fix") {
            let suggestions = diagnostics
                .iter()
                .flat_map(|d| d.suggestions.clone())
                .collect::<Vec<_>>();
            let fixed =
                adamantium_diagnostics::apply_machine_applicable(&source, &suggestions).unwrap();
            assert_ne!(source, fixed, "run-fix requires a machine-applicable edit");
            snapshot(&case.join("expected.fixed.ad"), &fixed);
            fs::write(project.join("code/main.ad"), &fixed).unwrap();
            let fixed_result = check(&project);
            assert!(
                fixed_result.status.success(),
                "fixed code failed: {}",
                String::from_utf8_lossy(&fixed_result.stderr)
            );
            let fixed_diagnostics = adamantium_cli::diagnose_input(&fixed, false).unwrap();
            for diagnostic in &diagnostics {
                if diagnostic.suggestions.iter().any(|suggestion| {
                    suggestion.applicability
                        == adamantium_diagnostics::Applicability::MachineApplicable
                }) {
                    assert!(
                        fixed_diagnostics
                            .iter()
                            .all(|fixed| fixed.code != diagnostic.code),
                        "targeted diagnostic survived the fix"
                    );
                }
            }
        }
        fs::remove_dir_all(project).unwrap();
    }
}
