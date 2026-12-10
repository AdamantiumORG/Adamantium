use adamantium_codegen::target::OperatingSystem;

use crate::{build_config::Config, *};

fn arguments(os: OperatingSystem) -> &'static [&'static str] {
    match os {
        OperatingSystem::Linux => &["-nostdlib", "-static", "-no-pie", "-Wl,-e,_start"],
        OperatingSystem::Macos => &["-nostdlib", "-Wl,-no_pie", "-Wl,-e,_main", "-lSystem"],
        OperatingSystem::Windows => &[
            "/nologo",
            "/machine:x64",
            "/subsystem:console",
            "/nodefaultlib",
            "/entry:main",
            "/dynamicbase",
            "/nxcompat",
            "kernel32.lib",
        ],
    }
}

pub(super) fn link(obj: &Path, exe: &Path, config: Option<&Config>) -> Result<(), String> {
    let target = adamantium_codegen::target::Target::parse(env!("ADAMANTIUM_HOST_TARGET"))?;
    if target.os == OperatingSystem::Windows {
        let linker =
            windows_linker().ok_or("could not find a Windows linker for standalone output")?;
        let mut command = Command::new(&linker);
        command.args(adamantium_linker::windows_linker_driver_arguments(&linker));
        command
            .args(arguments(target.os))
            .arg(obj)
            .arg(format!("/out:{}", exe.display()));
        if config.is_some_and(|config| config.flag("debug")) {
            command.arg("/debug");
        }
        if let Some(tools) = portable_tools_directory()
            && tools.join("lib").is_dir()
        {
            command.arg(format!("/libpath:{}", tools.join("lib").display()));
        }
        return execute(&mut command, "standalone Windows linker");
    }
    let mut command = Command::new(env::var_os("ADAMANTIUM_LINKER").unwrap_or_else(c_compiler));
    command
        .args(arguments(target.os))
        .arg(obj)
        .arg("-o")
        .arg(exe);
    if target.os == OperatingSystem::Linux
        && let Some(config) = config
    {
        configured_build::linker_options(&mut command, config)?;
    }
    execute(&mut command, "standalone system linker")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_linking_uses_platform_entry_and_system_libraries() {
        let linux = arguments(OperatingSystem::Linux);
        assert!(linux.contains(&"-Wl,-e,_start"));
        let windows = arguments(OperatingSystem::Windows);
        assert!(windows.contains(&"/entry:main"));
        assert!(windows.contains(&"/nodefaultlib"));
        assert!(windows.contains(&"kernel32.lib"));
        let macos = arguments(OperatingSystem::Macos);
        assert!(macos.contains(&"-Wl,-e,_main"));
        assert!(macos.contains(&"-lSystem"));
        assert!(!macos.contains(&"-static"));
    }
}
