use adamantium_stdlib::{environment, filesystem, process};

#[test]
fn paths_with_unicode_round_trip_as_text() {
    let root = std::env::temp_dir().join(format!(
        "adamantium-cross-platform-{}-\u{3bb}",
        std::process::id()
    ));
    let file = root.join("unicode-\u{6587}\u{4ef6}.txt");
    let _ = std::fs::remove_dir_all(&root);
    filesystem::create_directory(&root).unwrap();
    filesystem::write_text(&file, "\u{6587}\u{672c}\n").unwrap();
    assert_eq!(filesystem::read_text(&file).unwrap(), "\u{6587}\u{672c}\n");
    assert_eq!(filesystem::list(&root).unwrap(), [file]);
    filesystem::remove(&root).unwrap();
}

#[test]
fn process_arguments_are_not_interpreted_by_a_shell() {
    #[cfg(windows)]
    let output = process::Command::new("cmd")
        .argument("/d")
        .argument("/c")
        .argument("echo")
        .argument("Adamantium")
        .run()
        .unwrap();

    #[cfg(unix)]
    let output = process::Command::new("printf")
        .argument("%s")
        .argument("Adamantium")
        .run()
        .unwrap();

    assert_eq!(output.exit_code, Some(0));
    assert!(output.stdout.contains("Adamantium"));
    assert!(output.stderr.is_empty());
}

#[test]
fn current_directory_is_available_on_every_supported_host() {
    let directory = environment::current_directory().unwrap();
    assert!(!directory.is_empty());
    assert!(std::path::Path::new(&directory).is_dir());
}

#[cfg(unix)]
#[test]
fn host_non_utf8_worker() {
    if std::env::var_os("ADAMANTIUM_HOST_WORKER").is_none() {
        return;
    }
    assert!(environment::get("ADAMANTIUM_BAD_VALUE").is_err());
    assert!(environment::current_directory().is_err());
    use std::os::unix::ffi::OsStrExt;
    assert_eq!(
        environment::get_os("ADAMANTIUM_BAD_VALUE")
            .unwrap()
            .as_bytes(),
        b"value\xff"
    );
}

#[cfg(unix)]
#[test]
fn host_text_apis_do_not_silently_replace_non_utf8_bytes() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let root = std::env::temp_dir()
        .join(format!("adamantium-env-{}", std::process::id()))
        .join(OsStr::from_bytes(b"directory\xff"));
    std::fs::create_dir_all(&root).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "host_non_utf8_worker", "--nocapture"])
        .env("ADAMANTIUM_HOST_WORKER", "1")
        .env("ADAMANTIUM_BAD_VALUE", OsStr::from_bytes(b"value\xff"))
        .current_dir(&root)
        .output()
        .unwrap();
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[cfg(unix)]
#[test]
fn process_output_rejects_invalid_utf8() {
    for script in ["printf '\\377'", "printf '\\377' >&2"] {
        assert!(
            process::Command::new("sh")
                .argument("-c")
                .argument(script)
                .run()
                .is_err()
        );
    }
}

#[cfg(unix)]
#[test]
fn process_capture_is_bounded_for_both_pipes() {
    for script in ["head -c 2097152 /dev/zero", "head -c 2097152 /dev/zero >&2"] {
        assert!(
            process::Command::new("sh")
                .argument("-c")
                .argument(script)
                .run()
                .is_err()
        );
    }
}

#[cfg(unix)]
#[test]
fn process_output_limits_are_configurable_and_include_the_exact_boundary() {
    let command = process::Command::new("printf")
        .argument("%s")
        .argument("abcd");
    assert!(command.clone().output_limit(3).run().is_err());
    assert_eq!(command.output_limit(4).run().unwrap().stdout, "abcd");
    assert!(
        process::Command::new("printf")
            .argument("x")
            .output_limit(0)
            .run()
            .is_err()
    );
}
