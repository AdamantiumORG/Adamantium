use std::{
    io::{self, Write},
    process::{ExitCode, Output},
};

type TestResult = Option<(String, io::Result<Output>)>;

pub(super) fn report(
    results: Vec<TestResult>,
    verbose: bool,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> io::Result<ExitCode> {
    let (mut passed, mut failed, mut skipped) = (0, 0, 0);
    for result in results {
        let Some((name, result)) = result else {
            skipped += 1;
            continue;
        };
        let output = match result {
            Ok(output) => output,
            Err(error) => {
                failed += 1;
                writeln!(stdout, "test {name} ... FAILED")?;
                writeln!(stderr, "could not run test '{name}': {error}")?;
                continue;
            }
        };
        if output.status.success() {
            passed += 1;
            writeln!(stdout, "test {name} ... ok")?;
        } else {
            failed += 1;
            writeln!(stdout, "test {name} ... FAILED")?;
        }
        if verbose || !output.status.success() {
            stdout.write_all(&output.stdout)?;
            stderr.write_all(&output.stderr)?;
        }
    }
    if skipped != 0 {
        writeln!(stdout, "{skipped} test(s) not run after the first failure")?;
    }
    writeln!(
        stdout,
        "\ntest result: {}. {passed} passed; {failed} failed",
        if failed == 0 { "ok" } else { "FAILED" }
    )?;
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn launch_errors_do_not_hide_later_results_or_summary() {
        let missing =
            std::process::Command::new("/adamantium-nonexistent-test-executable").output();
        let success = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .output();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = super::report(
            vec![
                Some(("missing".into(), missing)),
                Some(("later".into(), success)),
                None,
            ],
            false,
            &mut stdout,
            &mut stderr,
        )
        .unwrap();
        assert_eq!(code, std::process::ExitCode::FAILURE);
        let stdout = String::from_utf8(stdout).unwrap();
        assert!(stdout.contains("test later ... ok"), "{stdout}");
        assert!(stdout.contains("1 passed; 1 failed"), "{stdout}");
        assert!(stdout.contains("1 test(s) not run"), "{stdout}");
        assert!(
            String::from_utf8(stderr)
                .unwrap()
                .contains("could not run test 'missing'")
        );
    }
}
