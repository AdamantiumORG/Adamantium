use std::path::{Path, PathBuf};

pub fn executable_name(name: &str, windows: bool) -> String {
    if windows && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

pub fn select_windows_linker(
    configured: Option<PathBuf>,
    tools: Option<&Path>,
    rust_sysroot: Option<&Path>,
) -> Option<PathBuf> {
    select_windows_linker_for_architecture(configured, tools, rust_sysroot, "x86_64")
}

pub fn select_windows_linker_for_architecture(
    configured: Option<PathBuf>,
    tools: Option<&Path>,
    rust_sysroot: Option<&Path>,
    architecture: &str,
) -> Option<PathBuf> {
    if let Some(configured) = configured {
        return Some(configured);
    }
    let bundled = tools.map(|directory| directory.join("lld-link.exe"));
    if bundled.as_ref().is_some_and(|path| path.is_file()) {
        return bundled;
    }
    let rust_lld = rust_sysroot.map(|root| {
        root.join(format!(
            "lib/rustlib/{architecture}-pc-windows-msvc/bin/rust-lld.exe"
        ))
    });
    rust_lld.filter(|path| path.is_file())
}

pub fn windows_linker_driver_arguments(linker: &Path) -> &'static [&'static str] {
    let name = linker
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if name.eq_ignore_ascii_case("rust-lld") || name.eq_ignore_ascii_case("lld") {
        &["-flavor", "link"]
    } else {
        &[]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arm64Platform {
    Windows,
    Linux,
}

pub fn arm64_link_arguments(
    platform: Arm64Platform,
    object: &Path,
    runtime: &Path,
    output: &Path,
) -> Vec<std::ffi::OsString> {
    match platform {
        Arm64Platform::Windows => vec![
            "-flavor".into(),
            "link".into(),
            "/machine:arm64".into(),
            "/subsystem:console".into(),
            "/entry:mainCRTStartup".into(),
            {
                let mut argument = std::ffi::OsString::from("/out:");
                argument.push(output);
                argument
            },
            object.as_os_str().to_owned(),
            runtime.as_os_str().to_owned(),
        ],
        Arm64Platform::Linux => vec![
            "-target".into(),
            "aarch64-unknown-linux-gnu".into(),
            object.as_os_str().to_owned(),
            runtime.as_os_str().to_owned(),
            "-o".into(),
            output.as_os_str().to_owned(),
        ],
    }
}
