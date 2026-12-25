use crate::*;
use adamantium_codegen::target::OperatingSystem;

pub fn build(root: &Path, config: &build_config::Config) -> Result<PathBuf, String> {
    let level = config.level();
    let (root, name, program) = analyze_configured(root, Some(config))?;
    let target = config.target;
    let directory = root.join("target").join(target.triple());
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let program =
        optimizer::optimize_with_inlining(program, "main", level, config.flag("inlining"))?;
    let source = directory.join(format!("{name}.c"));
    fs::write(
        &source,
        configured_build::gc_source(
            source_text(
                &program,
                "main",
                config.text("garbage-collector") == "ownership",
            )?,
            Some(config),
            true,
        ),
    )
    .map_err(|e| e.to_string())?;
    if config.text("emit") == "c" {
        return Ok(source);
    }
    let object = directory.join(format!("{name}.{}", target.object_extension()));
    let compiler = env::var_os("ADAMANTIUM_CC").unwrap_or_else(|| "clang".into());
    let mut command = Command::new(&compiler);
    command
        .args([
            "-target",
            target.triple(),
            "-std=c11",
            "-ffreestanding",
            "-fno-strict-aliasing",
            "-c",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&object);
    if let Some(sysroot) = env::var_os("ADAMANTIUM_SYSROOT") {
        command.arg("--sysroot").arg(sysroot);
    }
    configured_build::compiler_options(&mut command, config);
    configured_build::object(
        &mut command,
        "target C compiler",
        &source,
        &object,
        Some(config),
    )?;
    if config.text("emit") == "object" {
        return Ok(object);
    }
    let executable = directory.join(format!("{name}{}", target.executable_extension()));
    if target.triple() == env!("ADAMANTIUM_HOST_TARGET") {
        let runtime = directory.join("runtime.lib");
        fs::write(
            &runtime,
            include_bytes!(concat!(env!("OUT_DIR"), "/runtime.lib")),
        )
        .map_err(|e| e.to_string())?;
        link_configured(
            &directory,
            &name,
            &object,
            &runtime,
            &executable,
            Some(config),
        )?;
    } else {
        // Never link a foreign object against the embedded host runtime.
        let runtime = env::var_os("ADAMANTIUM_RUNTIME").ok_or_else(|| {
            format!(
                "cross-linking {} requires ADAMANTIUM_RUNTIME pointing to a runtime static library built for that target; use --emit object to compile without a target runtime",
                target.triple()
            )
        })?;
        let libraries = env::var("ADAMANTIUM_RUNTIME_LIBS").map_err(|_| {
            "cross-linking requires ADAMANTIUM_RUNTIME_LIBS with the target runtime's native-static-libs flags (may be empty)"
        })?;
        let mut command = Command::new(compiler);
        command
            .args(["-target", target.triple()])
            .arg(&object)
            .arg(runtime)
            .args(libraries.split_whitespace())
            .arg("-o")
            .arg(&executable);
        if target.triple().ends_with("-musl") {
            command.arg("-static");
        }
        if target.os == OperatingSystem::Windows {
            command.arg("-fuse-ld=lld");
        }
        if let Some(sysroot) = env::var_os("ADAMANTIUM_SYSROOT") {
            command.arg("--sysroot").arg(sysroot);
        }
        configured_build::linker_options(&mut command, config)?;
        execute(&mut command, "target C linker")?;
    }
    Ok(executable)
}

pub fn optimization_flag(level: optimizer::Level) -> &'static str {
    match level {
        optimizer::Level::O0 => "-O0",
        optimizer::Level::O1 => "-O1",
        optimizer::Level::O2 => "-O2",
        optimizer::Level::O3 => "-O3",
        optimizer::Level::Os => "-Os",
        // GCC lacks -Oz on older supported toolchains. Keep the portable
        // size profile compatible while applying the same typed-IR passes.
        optimizer::Level::Oz => "-Os",
    }
}

/// Read build inputs here, keeping filesystem access out of code generation.
pub fn source_text(
    program: &typed::Program,
    entry: &str,
    ownership: bool,
) -> Result<String, String> {
    let mut assets = std::collections::HashMap::new();
    for function in program.package_functions.values() {
        if !assets.contains_key(&function.wasm_path) {
            let bytes = fs::read(&function.wasm_path).map_err(|error| {
                format!("could not embed package '{}': {error}", function.wasm_path)
            })?;
            assets.insert(function.wasm_path.clone(), bytes);
        }
    }
    adamantium_codegen::portable::emit_with_scopes(program, entry, &assets, ownership)
}
