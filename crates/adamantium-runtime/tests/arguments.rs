use adamantium_runtime::types::{Type, Value};
use adamantium_runtime::{ArgumentSpec, ad_parse_arguments};
use std::{ffi::CString, process::Command};

#[test]
fn argument_worker() {
    let Ok(case) = std::env::var("ADAMANTIUM_ARGUMENT_CASE") else {
        return;
    };
    let values: Vec<&[u8]> = match case.as_str() {
        "invalid" => vec![b"program", b"--message", b"\xff"],
        "duplicate" => vec![b"program", b"--message", b"first", b"--message", b"second"],
        "inline" => vec![b"program", b"--message=--hello"],
        "empty" => vec![b"program", b"--message="],
        _ => unreachable!(),
    };
    let strings = values
        .into_iter()
        .map(|bytes| CString::new(bytes).unwrap())
        .collect::<Vec<_>>();
    let pointers = strings.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
    let spec = ArgumentSpec {
        name: b"message".as_ptr(),
        name_len: 7,
        ty: Type::List(Type::CHAR_ID).id(),
        optional: 0,
    };
    let mut output = Value::default();
    let code =
        unsafe { ad_parse_arguments(pointers.len(), pointers.as_ptr(), &spec, 1, &mut output) };
    if code == 0 {
        println!(
            "value={}",
            adamantium_runtime::types::display(output, Type::List(Type::CHAR_ID)).unwrap()
        );
    }
    std::process::exit(code as i32);
}

fn run(case: &str) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "argument_worker", "--nocapture"])
        .env("ADAMANTIUM_ARGUMENT_CASE", case)
        .output()
        .unwrap()
}

#[test]
fn invalid_utf8_values_have_an_argument_diagnostic() {
    let output = run("invalid");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("--message") && stderr.contains("UTF-8"),
        "{stderr}"
    );
}
#[test]
fn repeated_arguments_are_rejected() {
    let output = run("duplicate");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("duplicate")
    );
}
#[test]
fn inline_arguments_allow_option_like_and_empty_strings() {
    for (case, expected) in [("inline", "value=--hello"), ("empty", "value=")] {
        let output = run(case);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8(output.stdout).unwrap().contains(expected));
    }
}
