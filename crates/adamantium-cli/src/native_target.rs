use crate::*;
use adamantium_codegen::target::{OperatingSystem, Target};

#[derive(Clone, Copy)]
pub enum Emit {
    C,
    Object,
    Executable,
}
#[derive(Clone, Copy)]
pub struct Options {
    target: Target,
    emit: Emit,
}

pub fn arguments(arguments: Vec<OsString>) -> Result<(Option<Options>, Vec<OsString>), String> {
    let mut remaining = Vec::new();
    let mut target = None;
    let mut emit = None;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == "--target" {
            if target.is_some() {
                return Err("duplicate --target option".into());
            }
            let value = arguments
                .next()
                .ok_or("--target requires a target triple")?;
            target = Some(Target::parse(
                value.to_str().ok_or("target must be valid UTF-8")?,
            )?);
        } else if argument == "--emit" {
            if emit.is_some() {
                return Err("duplicate --emit option".into());
            }
            let value = arguments
                .next()
                .ok_or("--emit requires c, object, or executable")?;
            emit = Some(match value.to_str() {
                Some("c") => Emit::C,
                Some("object") => Emit::Object,
                Some("executable") => Emit::Executable,
                _ => return Err("--emit requires c, object, or executable".into()),
            });
        } else {
            remaining.push(argument);
        }
    }
    let options = if target.is_some() || emit.is_some() {
        Some(Options {
            target: match target {
                Some(target) => target,
                None => Target::parse(env!("ADAMANTIUM_HOST_TARGET"))?,
            },
            emit: emit.unwrap_or(Emit::Executable),
        })
    } else {
        None
    };
    Ok((options, remaining))
}

pub fn build(root: &Path, level: optimizer::Level, options: Options) -> Result<PathBuf, String> {
    let (root, name, program) = analyze(root)?;
    let target = options.target;
    let directory = root.join("target").join(target.triple());
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let program = optimizer::optimize(program, "main", level);
    let source = directory.join(format!("{name}.c"));
    fs::write(&source, source_text(&program, "main")?).map_err(|e| e.to_string())?;
    if matches!(options.emit, Emit::C) {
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
            optimization_flag(level),
            "-c",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&object);
    if let Some(sysroot) = env::var_os("ADAMANTIUM_SYSROOT") {
        command.arg("--sysroot").arg(sysroot);
    }
    execute(&mut command, "target C compiler")?;
    if matches!(options.emit, Emit::Object) {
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
        link(&directory, &name, &object, &runtime, &executable)?;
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
        execute(&mut command, "target C linker")?;
    }
    Ok(executable)
}

pub fn optimization_flag(level: optimizer::Level) -> &'static str {
    match level {
        optimizer::Level::O0 => "-O0",
        optimizer::Level::O1 => "-O1",
        optimizer::Level::O2 => "-O2",
        optimizer::Level::Os => "-Os",
    }
}

/// Read build inputs here, keeping filesystem access out of code generation.
pub fn source_text(program: &typed::Program, entry: &str) -> Result<String, String> {
    let mut assets = std::collections::HashMap::new();
    for function in program.package_functions.values() {
        if !assets.contains_key(&function.wasm_path) {
            let bytes = fs::read(&function.wasm_path).map_err(|error| {
                format!("could not embed package '{}': {error}", function.wasm_path)
            })?;
            assets.insert(function.wasm_path.clone(), bytes);
        }
    }
    adamantium_codegen::portable::emit_with_packages(program, entry, &assets)
}
