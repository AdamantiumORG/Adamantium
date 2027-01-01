//! Application of resolved configuration to the production toolchain.
use crate::*;
use build_config::{Config, Overrides};
use sha2::{Digest, Sha256};
use std::time::Instant;

pub fn run(root: &Path, overrides: Overrides) -> Result<(), String> {
    let configs = Config::load_targets(root, &overrides)?;
    for config in &configs {
        if overrides.print {
            print!("{}", config.render()?);
        }
        if overrides.explain {
            println!("{}", config.explain());
        }
    }
    if overrides.print || overrides.explain {
        return Ok(());
    }
    for artifact in build(root, &configs)? {
        println!("Built {}", artifact.display());
    }
    Ok(())
}

fn build(root: &Path, configs: &[Config]) -> Result<Vec<PathBuf>, String> {
    let config = &configs[0];
    let root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let lock = root.join(".adamantium-build-lock");
    let _guard = BuildLock::acquire(lock)?;
    let root = root.as_path();
    if config.portable && config.flag("incremental") {
        eprintln!("warning: incremental C compilation is unsupported; rebuilding the object");
    }
    if !config.portable && ["3", "z"].contains(&config.text("opt-level")) {
        eprintln!(
            "warning: NASM has no additional passes for opt-level={}; using Adamantium's {} pipeline",
            config.text("opt-level"),
            if config.text("opt-level") == "3" {
                "2"
            } else {
                "s"
            }
        );
    }
    let started = Instant::now();
    let (root, name, program) = analyze_configured(root, Some(config))?;
    let result = if config.target_explicit {
        let program = optimizer::optimize_with_inlining(
            program,
            "main",
            config.level(),
            config.flag("inlining"),
        )?;
        configs
            .iter()
            .map(|target| native_target::build(&root, &name, &program, target))
            .collect()
    } else {
        emit_configured(
            &root,
            &name,
            &program,
            "main",
            &name,
            config.level(),
            Some(config),
            config,
        )
        .map(|artifact| vec![artifact])
    };
    if config.flag("timings") {
        eprintln!("build time: {:.3}s", started.elapsed().as_secs_f64());
    }
    result
}

pub fn compiler_options(command: &mut Command, config: &Config) {
    command.arg(config.c_optimization());
    if !config.flag("inlining") {
        command.arg("-fno-inline");
    }
    if config.flag("debug") {
        command.arg("-g");
    }
    if config.text("target-cpu") == "generic" {
        command.arg(
            if config.target.architecture == adamantium_codegen::target::Architecture::Aarch64 {
                "-march=armv8-a"
            } else {
                "-march=x86-64"
            },
        );
    }
    if config.text("target-cpu") == "native" {
        command.arg(
            if config.target.architecture == adamantium_codegen::target::Architecture::Aarch64 {
                "-mcpu=native"
            } else {
                "-march=native"
            },
        );
    }
}

pub fn linker_options(command: &mut Command, config: &Config) -> Result<(), String> {
    if config.target.os == adamantium_codegen::target::OperatingSystem::Windows
        && config.flag("debug")
    {
        command.arg("-Wl,/debug");
    }
    let tool = match config.text("mode") {
        "gnu" => Some(("ld.bfd", "bfd")),
        "lld" => Some(("ld.lld", "lld")),
        "mold" => Some(("mold", "mold")),
        _ => None,
    };
    if let Some((executable, flavor)) = tool {
        if tool_path(executable.as_ref()).is_none() {
            return Err(format!(
                "requested linker '{executable}' is unavailable on PATH; install it or select linker.mode='auto'"
            ));
        }
        command.arg(format!("-fuse-ld={flavor}"));
    }
    for (key, argument) in [
        ("static", "-static"),
        ("dynamic", "-Wl,-Bdynamic"),
        ("dead-sections", "-Wl,--gc-sections"),
        ("strip", "-s"),
        ("relro", "-Wl,-z,relro"),
        ("immediate-binding", "-Wl,-z,now"),
        ("nx", "-Wl,-z,noexecstack"),
    ] {
        if config.flag(key) {
            command.arg(argument);
        }
    }
    if let Some(arguments) = config.values.get("args").and_then(toml::Value::as_array) {
        for argument in arguments {
            if let Some(argument) = argument.as_str() {
                command.arg(argument);
            }
        }
    }
    Ok(())
}

fn tool_path(program: &std::ffi::OsStr) -> Option<PathBuf> {
    let executable = |path: &Path| {
        if !path.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            path.metadata()
                .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };
    let path = Path::new(program);
    if path.components().count() > 1 {
        return executable(path).then(|| path.to_owned());
    }
    env::split_paths(&env::var_os("PATH")?)
        .map(|root| root.join(program))
        .find(|path| executable(path))
}

/// Cache NASM objects only: generated assembly has no include-file dependencies.
/// C compilation is deliberately uncached because headers, sysroots and compiler
/// driver subprocesses are additional inputs that cannot yet be tracked fully.
/// Always regenerate frontend/backend output and always relink the runtime.
pub fn object(
    command: &mut Command,
    label: &str,
    source: &Path,
    output: &Path,
    config: Option<&Config>,
) -> Result<(), String> {
    let Some(config) = config.filter(|c| {
        c.flag("incremental")
            && !c.portable
            && env::var_os("NASMENV").is_none()
            && env::var_os("ADAMANTIUM_NASM").is_none()
    }) else {
        return execute(command, label);
    };
    let mut hash = Sha256::new();
    hash.update(fs::read(source).map_err(|e| e.to_string())?);
    hash.update(config.render()?);
    hash.update(env!("CARGO_PKG_VERSION"));
    hash.update(format!("{command:?}"));
    // Hash the actual tool and compiler, not just their version strings.
    let Some(tool) = tool_path(command.get_program()) else {
        return execute(command, label);
    };
    let mut resolved = Command::new(&tool);
    resolved.args(command.get_args());
    if let Some(directory) = command.get_current_dir() {
        resolved.current_dir(directory);
    }
    for (name, value) in command.get_envs() {
        if let Some(value) = value {
            resolved.env(name, value);
        } else {
            resolved.env_remove(name);
        }
    }
    *command = resolved;
    hash.update(fs::read(tool).map_err(|e| e.to_string())?);
    hash.update(
        fs::read(env::current_exe().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?,
    );
    let mut environment = env::vars_os().collect::<Vec<_>>();
    environment.sort();
    for (key, value) in environment {
        hash.update(format!("{key:?}={value:?}\0"));
    }
    let key = format!("{:x}", hash.finalize());
    let stamp = output.with_extension("object-cache");
    if let (Ok(record), Ok(bytes)) = (fs::read_to_string(&stamp), fs::read(output)) {
        let digest = format!("{:x}", Sha256::digest(&bytes));
        if record == format!("{key}\n{digest}") {
            if config.flag("timings") {
                eprintln!("object cache hit: {}", output.display());
            }
            return Ok(());
        }
    }
    // Remove the previous success stamp before invoking a tool that may fail.
    if stamp.exists() {
        fs::remove_file(&stamp).map_err(|e| e.to_string())?;
    }
    execute(command, label)?;
    let digest = format!(
        "{:x}",
        Sha256::digest(fs::read(output).map_err(|e| e.to_string())?)
    );
    fs::write(stamp, format!("{key}\n{digest}")).map_err(|e| e.to_string())
}

pub(crate) struct BuildLock(PathBuf);
impl BuildLock {
    pub(crate) fn acquire(path: PathBuf) -> Result<Self, String> {
        fs::OpenOptions::new().write(true).create_new(true).open(&path)
            .map_err(|e| format!("another build may be using this project: {}: {e}; remove the lock only after that build has stopped", path.display()))?;
        Ok(Self(path))
    }
}
impl Drop for BuildLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Disable collection and frame registration when automatic GC is disabled.
/// Runtime backing storage is still released when the process exits.
pub fn gc_source(source: String, config: Option<&Config>, portable: bool) -> String {
    if config.is_some_and(|config| config.text("garbage-collector") == "normal") {
        return source;
    }
    if portable {
        source.replace("ad_gc_collect();", "((void)0);")
    } else {
        let mut source = source;
        for prefix in ["ad_gc_", "ad_linux_gc_"] {
            for operation in ["collect", "enter", "leave"] {
                source = source.replace(&format!("    call {prefix}{operation}\n"), "");
            }
        }
        let mut skipping_wrapper = false;
        source
            .lines()
            .filter(|line| {
                if !line.starts_with(' ') && line.ends_with(':') {
                    skipping_wrapper = line.starts_with("ad_linux_gc_");
                }
                !skipping_wrapper
                    && !line.contains("extern ad_gc_")
                    && !line.contains("extern _ad_gc_")
            })
            .map(|line| format!("{line}\n"))
            .collect()
    }
}

#[cfg(test)]
mod native_gc_tests {
    #[test]
    fn disabled_gc_has_no_symbols_or_wrappers() {
        let source = adamantium_codegen::LINUX_RUNTIME.to_owned();
        let output = super::gc_source(source, None, false);
        assert!(!output.contains("ad_gc_"));
        assert!(!output.contains("ad_linux_gc_"));
    }
}
