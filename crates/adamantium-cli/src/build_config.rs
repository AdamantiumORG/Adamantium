//! Build-file parsing, profile resolution and capability validation.
use crate::optimizer::Level;
use adamantium_codegen::target::{OperatingSystem, Target};
use std::{collections::BTreeMap, ffi::OsString, fs, path::Path};

const DEFAULTS: &str = r#"
garbage-collector = "ownership"
on-memory-leak = "pass"
on-unsafe-code = "pass"
opt-level = "1"
lto = "off"
codegen-units = 1
debug = false
strip = false
target = "native"
target-cpu = "generic"
backend = "auto"
emit = "executable"
mode = "auto"
incremental = false
timings = false
jobs = 1
pointer-width = 64
endianness = "little"
relro = false
immediate-binding = false
nx = false
static = false
dynamic = false
dead-sections = false
args = []
overflow-checks = true
bounds-checks = true
save-temps = true
warnings = "default"
visibility = "default"
panic = "abort"
"#;

const BUILTINS: &str = r#"
[dev]
opt-level = "1"
[default]
opt-level = "1"
[debug]
opt-level = "0"
debug = true
[release]
opt-level = "2"
strip = true
[performance]
inherits = "release"
backend = "c"
opt-level = "3"
[ size ]
inherits = "release"
opt-level = "s"
[fast-build]
opt-level = "1"
incremental = true
[ultra]
inherits = "performance"
target-cpu = "native"
[native]
backend = "c"
opt-level = "2"
target-cpu = "native"
[portable]
backend = "c"
opt-level = "2"
target-cpu = "generic"
[benchmark]
opt-level = "2"
timings = true
[ safe ]
opt-level = "1"
relro = true
immediate-binding = true
nx = true
"#;
const PROFILE_KEYS: &[&str] = &[
    "compileto",
    "compiled_assets_dir",
    "garbage-collector",
    "on-memory-leak",
    "on-unsafe-code",
    "inherits",
    "opt-level",
    "lto",
    "codegen-units",
    "debug",
    "strip",
    "backend",
    "target-cpu",
    "incremental",
    "timings",
    "overflow-checks",
    "bounds-checks",
    "panic",
    "inlining",
    "constant-folding",
    "constant-propagation",
    "dead-code-elimination",
    "peephole",
    "loop-unrolling",
    "loop-vectorization",
    "slp-vectorization",
    "common-subexpression-elimination",
    "function-merging",
    "tail-call-optimization",
    "strength-reduction",
    "instruction-combining",
    "global-value-numbering",
    "interprocedural-optimization",
    "whole-program-optimization",
    "relro",
    "immediate-binding",
    "nx",
];
const UNSUPPORTED_PASSES: &[&str] = &[
    "loop-unrolling",
    "loop-vectorization",
    "slp-vectorization",
    "common-subexpression-elimination",
    "function-merging",
    "tail-call-optimization",
    "strength-reduction",
    "instruction-combining",
    "global-value-numbering",
    "interprocedural-optimization",
    "whole-program-optimization",
];

#[derive(Default)]
pub struct Overrides {
    values: toml::Table,
    pub print: bool,
    pub explain: bool,
}
impl Overrides {
    pub fn arguments(args: Vec<OsString>) -> Result<(Self, Vec<OsString>), String> {
        let mut result = Self::default();
        let mut remaining = Vec::new();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let text = arg
                .to_str()
                .ok_or("configuration arguments must be UTF-8")?;
            if text == "--print-config" {
                result.print = true;
                continue;
            }
            if text == "--explain-optimizations" {
                result.explain = true;
                continue;
            }
            if text == "--release" {
                if result
                    .values
                    .insert("profile".into(), "release".into())
                    .is_some()
                {
                    return Err("duplicate configuration option 'profile'".into());
                }
                continue;
            }
            if text == "--timings" {
                result.values.insert("timings".into(), true.into());
                continue;
            }
            let key = match text {
                "--profile" => "profile",
                "--garbage-collector" => "garbage-collector",
                "--target" => "target",
                "--target-cpu" => "target-cpu",
                "--lto" => "lto",
                "--opt-level" => "opt-level",
                "--emit" => "emit",
                "--linker" => "mode",
                "-O0" | "-O1" | "-O2" | "-O3" | "-Os" | "-Oz" => "opt-level",
                _ if text.starts_with("-O") => {
                    return Err(format!(
                        "unknown optimization level '{text}'; expected -O0, -O1, -O2, -O3, -Os, or -Oz"
                    ));
                }
                _ if text.starts_with("--") && text.len() > 2 && !text.contains('=') => {
                    if result
                        .values
                        .insert("profile".into(), text[2..].into())
                        .is_some()
                    {
                        return Err("duplicate configuration option 'profile'".into());
                    }
                    continue;
                }
                _ if text.starts_with('-') => {
                    return Err(format!("unknown option '{text}'; use --help"));
                }
                _ => {
                    remaining.push(arg);
                    continue;
                }
            };
            let value = if let Some(level) = text.strip_prefix("-O") {
                level.to_owned()
            } else {
                args.next()
                    .ok_or_else(|| format!("{text} requires a value"))?
                    .into_string()
                    .map_err(|_| format!("{text} requires UTF-8"))?
            };
            if result.values.insert(key.into(), value.into()).is_some() {
                return Err(if key == "opt-level" {
                    "only one optimization level may be specified".into()
                } else {
                    format!("duplicate configuration option '{key}'")
                });
            }
        }
        Ok((result, remaining))
    }
}

pub struct Config {
    pub values: toml::Table,
    pub target: Target,
    pub target_explicit: bool,
    pub portable: bool,
}
fn string<'a>(table: &'a toml::Table, key: &str) -> Option<&'a str> {
    table.get(key).and_then(toml::Value::as_str)
}
fn check_keys(table: &toml::Table, keys: &[&str]) -> Result<(), String> {
    for key in table.keys() {
        if !keys.contains(&key.as_str()) {
            return Err(format!("configuration: unknown field '{key}'"));
        }
    }
    Ok(())
}
fn resolve(
    name: &str,
    profiles: &BTreeMap<String, toml::Table>,
    stack: &mut Vec<String>,
) -> Result<toml::Table, String> {
    if stack.len() >= 128 {
        return Err("configuration: profile inheritance exceeds 128 levels".into());
    }
    if stack.iter().any(|item| item == name) {
        return Err(format!(
            "configuration: circular profile inheritance: {} -> {name}",
            stack.join(" -> ")
        ));
    }
    let profile = profiles
        .get(name)
        .ok_or_else(|| format!("configuration: unknown parent or selected profile '{name}'"))?;
    stack.push(name.into());
    let mut resolved = if let Some(parent) = profile.get("inherits") {
        resolve(
            parent
                .as_str()
                .ok_or("configuration: inherits must be a string")?,
            profiles,
            stack,
        )?
    } else {
        toml::Table::new()
    };
    resolved.extend(profile.clone());
    resolved.remove("inherits");
    stack.pop();
    Ok(resolved)
}
impl Config {
    pub fn load(root: &Path, overrides: &Overrides) -> Result<Self, String> {
        Self::load_targets(root, overrides)?
            .into_iter()
            .next()
            .ok_or_else(|| "configuration: no compilation targets".into())
    }

    pub fn load_targets(root: &Path, overrides: &Overrides) -> Result<Vec<Self>, String> {
        let path = if root.join("settings.toml").exists() {
            root.join("settings.toml")
        } else {
            root.join("Adamantium.toml")
        };
        let file = match fs::read_to_string(&path) {
            Ok(text) => text
                .parse::<toml::Table>()
                .map_err(|e| format!("configuration {}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(format!("configuration {}: {e}", path.display())),
        };
        if !root.join("settings.toml").exists() {
            check_keys(
                &file,
                &[
                    "heading",
                    "dev",
                    "release",
                    "build",
                    "profile",
                    "target",
                    "linker",
                    "security",
                    "diagnostics",
                ],
            )?;
        }
        let mut profiles = BTreeMap::new();
        let builtins = BUILTINS.parse::<toml::Table>().map_err(|e| e.to_string())?;
        for (name, value) in builtins {
            let mut profile = value.as_table().ok_or("invalid built-in profile")?.clone();
            if !cfg!(target_os = "linux") {
                for key in ["strip", "relro", "immediate-binding", "nx"] {
                    profile.remove(key);
                }
                if name == "safe" {
                    profile.insert("debug".into(), true.into());
                }
            }
            profiles.insert(name, profile);
        }
        if let Some(user) = file.get("profile") {
            for (name, value) in user
                .as_table()
                .ok_or("configuration: profile must be a table")?
            {
                let table = value
                    .as_table()
                    .ok_or("configuration: each profile must be a table")?;
                check_keys(table, PROFILE_KEYS)?;
                profiles
                    .entry(name.clone())
                    .or_default()
                    .extend(table.clone());
            }
        }
        if path.file_name().is_some_and(|name| name == "settings.toml") {
            adamantium_project::read_manifest(root).map_err(|errors| errors.join("\n"))?;
        }
        for (name, value) in &file {
            if ![
                "heading",
                "build",
                "profile",
                "target",
                "linker",
                "security",
                "diagnostics",
            ]
            .contains(&name.as_str())
            {
                let table = value
                    .as_table()
                    .ok_or_else(|| format!("configuration: {name} must be a table"))?;
                check_keys(table, PROFILE_KEYS)?;
                profiles
                    .entry(name.clone())
                    .or_default()
                    .extend(table.clone());
            }
        }
        // Validate every profile, including unselected ones, in sorted order.
        for name in profiles.keys() {
            let resolved = resolve(name, &profiles, &mut Vec::new())?;
            validate_values(&resolved)?;
        }
        let mut sections = toml::Table::new();
        for (section, keys) in [
            (
                "build",
                &[
                    "profile",
                    "target",
                    "backend",
                    "incremental",
                    "jobs",
                    "timings",
                    "cache",
                    "ir-cache",
                    "object-cache",
                    "memory-limit",
                ] as &[&str],
            ),
            (
                "target",
                &[
                    "target-cpu",
                    "pointer-width",
                    "endianness",
                    "relocation-model",
                    "calling-convention",
                    "simd",
                    "sse",
                    "sse2",
                    "avx",
                    "avx2",
                    "avx-512",
                    "fma",
                ],
            ),
            (
                "linker",
                &[
                    "mode",
                    "static",
                    "dynamic",
                    "dead-sections",
                    "strip",
                    "pie",
                    "pic",
                    "relro",
                    "immediate-binding",
                    "args",
                    "debug-compression",
                    "visibility",
                ],
            ),
            (
                "security",
                &[
                    "stack-protector",
                    "stack-clash-protection",
                    "overflow-checks",
                    "bounds-checks",
                    "nx",
                    "cet",
                ],
            ),
            (
                "diagnostics",
                &[
                    "debug",
                    "backtraces",
                    "sanitizers",
                    "coverage",
                    "emit",
                    "warnings",
                    "foreign_language_suggestions",
                    "save-temps",
                ],
            ),
        ] {
            if let Some(value) = file.get(section) {
                let table = value
                    .as_table()
                    .ok_or_else(|| format!("configuration: {section} must be a table"))?;
                check_keys(table, keys)?;
                sections.extend(table.clone());
            }
        }
        validate_values(&sections)?;
        let selected = string(&overrides.values, "profile")
            .or_else(|| string(&sections, "profile"))
            .unwrap_or("dev");
        let mut values = DEFAULTS.parse::<toml::Table>().map_err(|e| e.to_string())?;
        values.extend(resolve(selected, &profiles, &mut Vec::new())?);
        values.extend(sections.clone());
        values.extend(overrides.values.clone());
        values.insert("profile".into(), selected.into());
        validate_values(&values)?;
        if let Some(level) = values.get("opt-level").and_then(toml::Value::as_integer) {
            values.insert("opt-level".into(), level.to_string().into());
        }
        if let Some(list) = values.get("compileto")
            && !overrides.values.contains_key("target")
            && !sections.contains_key("target")
        {
            return compile_targets(list)?
                .into_iter()
                .map(|target| {
                    let mut values = values.clone();
                    values.insert("target".into(), target.triple().into());
                    Self::for_target(values, &sections, overrides)
                })
                .collect();
        }
        Ok(vec![Self::for_target(values, &sections, overrides)?])
    }

    fn for_target(
        mut values: toml::Table,
        sections: &toml::Table,
        overrides: &Overrides,
    ) -> Result<Self, String> {
        let triple = string(&values, "target").unwrap_or("native");
        let target_explicit = triple != "native"
            || (overrides.values.contains_key("emit")
                && string(&values, "emit") != Some("assembly")
                && string(&values, "backend") != Some("nasm"));
        let target = Target::parse(if triple != "native" {
            triple
        } else {
            env!("ADAMANTIUM_HOST_TARGET")
        })?;
        if target.triple().ends_with("-musl") {
            if sections.get("static").and_then(toml::Value::as_bool) == Some(false) {
                return Err(
                    "configuration: static=false is unsupported for the musl runtime".into(),
                );
            }
            values.insert("static".into(), true.into());
        }
        if target.triple().ends_with("-musl")
            && values.get("dynamic").and_then(toml::Value::as_bool) == Some(true)
        {
            return Err("configuration: dynamic musl linking is unsupported; the runtime requires static linking".into());
        }
        if values
            .get("args")
            .and_then(toml::Value::as_array)
            .is_some_and(|args| !args.is_empty())
            && ([
                "nx",
                "relro",
                "immediate-binding",
                "strip",
                "static",
                "dynamic",
                "dead-sections",
            ]
            .iter()
            .any(|key| values.get(*key).and_then(toml::Value::as_bool) == Some(true))
                || string(&values, "mode") != Some("auto"))
        {
            return Err("configuration: custom linker args cannot be combined with structured linker or security settings; configure one policy explicitly".into());
        }
        let cpu = string(&values, "target-cpu").unwrap_or("generic");
        if cpu == "native" && target.triple() != env!("ADAMANTIUM_HOST_TARGET") {
            return Err("configuration: native CPU requires the host target".into());
        }
        let portable = match string(&values, "backend").unwrap_or("auto") {
            "c" => true,
            "nasm" => false,
            _ => {
                target_explicit
                    || cpu == "native"
                    || string(&values, "emit") == Some("c")
                    || crate::portable_backend()?
            }
        };
        if !portable && (target_explicit || string(&values, "emit") == Some("c")) {
            return Err(
                "configuration: explicit targets and C output require backend='c' or 'auto'".into(),
            );
        }
        if target.os != OperatingSystem::Linux
            && values
                .get("args")
                .and_then(toml::Value::as_array)
                .is_some_and(|args| !args.is_empty())
        {
            return Err("configuration: custom linker args currently require Linux".into());
        }
        if !portable
            && (target.triple() != env!("ADAMANTIUM_HOST_TARGET") || cfg!(target_arch = "aarch64"))
        {
            return Err("configuration: NASM only supports host x86-64 builds".into());
        }
        if !portable && cpu == "native" {
            return Err("configuration: native CPU tuning requires backend='c'".into());
        }
        if portable && string(&values, "emit") == Some("assembly") {
            return Err(
                "configuration: assembly output currently requires the NASM backend".into(),
            );
        }
        for key in [
            "relro",
            "immediate-binding",
            "nx",
            "dead-sections",
            "static",
            "dynamic",
            "strip",
        ] {
            if values.get(key).and_then(toml::Value::as_bool) == Some(true)
                && target.os != OperatingSystem::Linux
            {
                return Err(format!(
                    "configuration: '{key}' is currently supported only for Linux targets"
                ));
            }
        }
        if string(&values, "mode") != Some("auto") && target.os != OperatingSystem::Linux {
            return Err(
                "configuration: explicit GNU/LLD/mold linker selection currently requires Linux"
                    .into(),
            );
        }
        let level = string(&values, "opt-level").unwrap_or("1");
        let inline_default = ["2", "3"].contains(&level);
        let peephole_default = !portable && ["2", "3", "s", "z"].contains(&level);
        values.entry("inlining").or_insert(inline_default.into());
        values.entry("peephole").or_insert(peephole_default.into());
        if portable && values.get("peephole").and_then(toml::Value::as_bool) == Some(true) {
            return Err(
                "configuration: Adamantium peephole optimization requires the NASM backend".into(),
            );
        }
        if values.get("jobs").and_then(toml::Value::as_str) == Some("auto") {
            values.insert("jobs".into(), 1.into());
        }
        values.insert("target".into(), target.triple().into());
        values.insert("backend".into(), if portable { "c" } else { "nasm" }.into());
        Ok(Self {
            values,
            target,
            target_explicit,
            portable,
        })
    }
    pub fn assets_directory(&self, root: &Path) -> std::path::PathBuf {
        root.join(string(&self.values, "compiled_assets_dir").unwrap_or("target"))
    }
    pub fn flag(&self, key: &str) -> bool {
        self.values
            .get(key)
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }
    pub fn text(&self, key: &str) -> &str {
        string(&self.values, key).unwrap_or("")
    }
    pub fn level(&self) -> Level {
        match self.text("opt-level") {
            "0" => Level::O0,
            "1" => Level::O1,
            "s" => Level::Os,
            "z" => Level::Oz,
            "3" => Level::O3,
            _ => Level::O2,
        }
    }
    pub fn c_optimization(&self) -> String {
        format!("-O{}", self.text("opt-level"))
    }
    pub fn render(&self) -> Result<String, String> {
        toml::to_string_pretty(&self.values).map_err(|e| e.to_string())
    }
    pub fn explain(&self) -> String {
        let mut lines = vec![format!(
            "profile: {}; backend: {}",
            self.text("profile"),
            self.text("backend")
        )];
        for (pass, enabled) in [
            ("constant-folding", self.level() != Level::O0),
            ("constant-propagation", self.level() != Level::O0),
            ("dead-code-elimination", self.level().is_aggressive()),
            ("inlining", self.flag("inlining")),
            ("peephole", self.flag("peephole")),
        ] {
            lines.push(format!(
                "{pass}: {} (Adamantium typed IR / NASM pipeline)",
                if enabled { "enabled" } else { "disabled" }
            ));
        }
        for pass in UNSUPPORTED_PASSES.iter().copied().chain(["lto"]) {
            lines.push(format!(
                "{pass}: unsupported (no Adamantium implementation)"
            ));
        }
        lines.push("Level 3 adds bounded loop unrolling and larger inlining budgets; level z uses size passes; the C backend also receives the requested level. Debug information describes generated code, not Adamantium source. Runtime overflow and bounds checks remain enabled. Cargo profiles optimize the compiler itself separately.".into());
        lines.join("\n")
    }
}
fn compile_targets(value: &toml::Value) -> Result<Vec<Target>, String> {
    let list = value
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or("configuration: compileto requires a nonempty array of target names")?;
    let mut targets = Vec::new();
    for item in list {
        let target = match item
            .as_str()
            .ok_or("configuration: compileto entries must be strings")?
        {
            "auto" => env!("ADAMANTIUM_HOST_TARGET"),
            "linux-x86-64-gnu" => "x86_64-unknown-linux-gnu",
            "win11-x86-64" => "x86_64-pc-windows-msvc",
            triple => triple,
        };
        let target = Target::parse(target)?;
        if targets.contains(&target) {
            return Err(format!(
                "configuration: duplicate compilation target '{}'",
                target.triple()
            ));
        }
        targets.push(target);
    }
    Ok(targets)
}

fn validate_values(values: &toml::Table) -> Result<(), String> {
    for (key, value) in values {
        let invalid =
            || format!("configuration: invalid or unsupported value for '{key}': {value}");
        match key.as_str() {
            "compileto" => {
                compile_targets(value)?;
            }
            "compiled_assets_dir" => {
                let path = Path::new(value.as_str().ok_or_else(invalid)?);
                if path.as_os_str().is_empty()
                    || !path
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_)))
                {
                    return Err(invalid());
                }
            }
            "constant-folding" | "constant-propagation" | "dead-code-elimination" => {
                return Err(format!(
                    "configuration: individual '{key}' selection is unsupported; select opt-level instead (passes are coupled)"
                ));
            }
            "on-memory-leak" | "on-unsafe-code" => {
                if ![Some("abort"), Some("warning"), Some("pass")].contains(&value.as_str()) {
                    return Err(invalid());
                }
            }
            "garbage-collector" => {
                if ![Some("none"), Some("normal"), Some("ownership")].contains(&value.as_str()) {
                    return Err(invalid());
                }
            }
            "opt-level" => {
                let text = value
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| value.as_integer().map(|n| n.to_string()))
                    .ok_or_else(invalid)?;
                if !["0", "1", "2", "3", "s", "z"].contains(&text.as_str()) {
                    return Err(invalid());
                }
            }
            "profile" | "inherits" | "target" => {
                if value.as_str().is_none() {
                    return Err(invalid());
                }
            }
            "lto" => {
                if value.as_str() != Some("off") {
                    return Err(format!(
                        "configuration: lto is unsupported; use 'off' (received {value})"
                    ));
                }
            }
            "codegen-units" => {
                if value.as_integer() != Some(1) {
                    return Err(invalid());
                }
            }
            "backend" => {
                if ![Some("auto"), Some("c"), Some("nasm")].contains(&value.as_str()) {
                    return Err(invalid());
                }
            }
            "target-cpu" => {
                if ![Some("generic"), Some("native")].contains(&value.as_str()) {
                    return Err(invalid());
                }
            }
            "emit" => {
                if ![
                    Some("c"),
                    Some("assembly"),
                    Some("object"),
                    Some("executable"),
                ]
                .contains(&value.as_str())
                {
                    return Err(invalid());
                }
            }
            "mode" => {
                if ![Some("auto"), Some("gnu"), Some("lld"), Some("mold")].contains(&value.as_str())
                {
                    return Err(invalid());
                }
            }
            "inlining"
            | "peephole"
            | "debug"
            | "strip"
            | "incremental"
            | "timings"
            | "relro"
            | "immediate-binding"
            | "nx"
            | "dead-sections"
            | "static"
            | "dynamic"
            | "foreign_language_suggestions" => {
                if value.as_bool().is_none() {
                    return Err(invalid());
                }
            }
            "overflow-checks" | "bounds-checks" | "save-temps" => {
                if value.as_bool() != Some(true) {
                    return Err(invalid());
                }
            }
            "jobs" => {
                if value.as_str() != Some("auto") && value.as_integer() != Some(1) {
                    return Err("configuration: parallel compilation is unsupported; jobs must be 1 or 'auto' (one compilation unit)".into());
                }
            }
            "args" => {
                if !value
                    .as_array()
                    .is_some_and(|a| a.iter().all(|v| v.as_str().is_some()))
                {
                    return Err(invalid());
                }
            }
            "simd" | "sse" | "sse2" | "avx" | "avx2" | "avx-512" | "fma" => {
                return Err(format!(
                    "configuration: individual CPU feature '{key}' selection is unsupported; use generic or native target-cpu"
                ));
            }
            "pointer-width" => {
                if value.as_integer() != Some(64) {
                    return Err(invalid());
                }
            }
            "endianness" => {
                if value.as_str() != Some("little") {
                    return Err(invalid());
                }
            }
            "warnings" => {
                if value.as_str() != Some("default") {
                    return Err(invalid());
                }
            }
            "visibility" => {
                if value.as_str() != Some("default") {
                    return Err(invalid());
                }
            }
            "panic" => {
                if value.as_str() != Some("abort") {
                    return Err(invalid());
                }
            }
            _ => {
                if value.as_bool() != Some(false) {
                    return Err(format!(
                        "configuration: '{key}' is unsupported by this compiler (received {value})"
                    ));
                }
            }
        }
    }
    if values.get("inlining").and_then(toml::Value::as_bool) == Some(true)
        && values
            .get("opt-level")
            .is_some_and(|v| v.as_str() == Some("0") || v.as_integer() == Some(0))
    {
        return Err(
            "configuration: inlining=true conflicts with opt-level=0; select level 1 or higher"
                .into(),
        );
    }
    if values.get("static").and_then(toml::Value::as_bool) == Some(true)
        && values.get("dynamic").and_then(toml::Value::as_bool) == Some(true)
    {
        return Err("configuration: static and dynamic linking conflict".into());
    }
    Ok(())
}
