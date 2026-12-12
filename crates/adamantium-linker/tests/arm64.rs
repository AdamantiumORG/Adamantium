use adamantium_linker::{Arm64Platform, arm64_link_arguments};
use std::path::Path;

#[test]
fn selects_arm64_for_windows_and_linux_linkers() {
    let windows = arm64_link_arguments(
        Arm64Platform::Windows,
        Path::new("main.obj"),
        Path::new("runtime.lib"),
        Path::new("main.exe"),
    );
    assert!(windows.iter().any(|argument| argument == "/machine:arm64"));
    let linux = arm64_link_arguments(
        Arm64Platform::Linux,
        Path::new("main.o"),
        Path::new("runtime.a"),
        Path::new("main"),
    );
    assert!(
        linux
            .iter()
            .any(|argument| argument == "aarch64-unknown-linux-gnu")
    );
}

#[cfg(unix)]
#[test]
fn preserves_non_utf8_linker_paths() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let object = Path::new(OsStr::from_bytes(b"object\xff.o"));
    let output = Path::new(OsStr::from_bytes(b"output\xff"));
    for platform in [Arm64Platform::Windows, Arm64Platform::Linux] {
        let args = arm64_link_arguments(platform, object, object, output);
        assert!(
            args.iter()
                .any(|arg| std::ffi::OsStr::new(arg).as_bytes() == object.as_os_str().as_bytes())
        );
    }
}
