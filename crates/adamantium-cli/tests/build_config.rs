use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "adamantium-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("project.toml"),
            "name='ConfigTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(
            root.join("code/main.ad"),
            "fun main() { print.newline(6*7); }",
        )
        .unwrap();
        Self(root)
    }
    fn config(&self, text: &str) {
        fs::write(self.0.join("Adamantium.toml"), text).unwrap();
    }
    fn build(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}
#[test]
fn resolves_defaults_file_inheritance_and_cli_precedence() {
    let p = Project::new();
    let defaults = success(&p.build(&["--print-config"]));
    assert!(defaults.contains("opt-level = \"1\""), "{defaults}");
    assert!(defaults.contains("jobs = 1"), "{defaults}");
    assert!(defaults.contains("nx = false"), "{defaults}");
    p.config("[build]\nprofile='custom'\n[profile.base]\ninherits='release'\nopt-level=0\n[profile.custom]\ninherits='base'\nstrip=false\n");
    let configured = success(&p.build(&["--print-config"]));
    assert!(configured.contains("opt-level = \"0\""), "{configured}");
    let overridden = success(&p.build(&["--opt-level", "2", "--print-config"]));
    assert!(overridden.contains("opt-level = \"2\""), "{overridden}");
    assert!(!p.0.join("target").exists());
}
#[test]
fn rejects_invalid_configuration_and_inheritance() {
    let p = Project::new();
    for (text, expected) in [
        ("[build", "configuration"),
        ("[build]\njbos=2", "unknown field"),
        (
            "[profile.a]\ninherits='b'\n[profile.b]\ninherits='a'",
            "circular",
        ),
        ("[profile.a]\ninherits='missing'", "unknown parent"),
        ("[profile.a]\nopt-level=9", "opt-level"),
        ("[security]\nstack-protector=true", "unsupported"),
    ] {
        p.config(text);
        let o = p.build(&["--print-config"]);
        assert!(!o.status.success(), "{text}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}
#[test]
fn profiles_and_unsupported_options_are_explained() {
    let p = Project::new();
    for profile in [
        "debug",
        "release",
        "performance",
        "size",
        "fast-build",
        "ultra",
        "safe",
        "benchmark",
        "portable",
        "native",
    ] {
        success(&p.build(&["--profile", profile, "--print-config"]));
    }
    let explanation = success(&p.build(&["--profile", "performance", "--explain-optimizations"]));
    assert!(
        explanation.contains("constant-folding: enabled"),
        "{explanation}"
    );
    assert!(explanation.contains("lto: unsupported"), "{explanation}");
    for args in [
        vec!["--lto", "thin"],
        vec!["--target", "bogus"],
        vec!["--opt-level", "9"],
        vec!["--target-cpu", "invented"],
        vec!["--emit", "llvm-ir"],
    ] {
        assert!(!p.build(&args).status.success(), "{args:?}");
    }
}
#[cfg(target_arch = "x86_64")]
#[test]
fn emits_real_assembly_and_backend_source_for_different_profiles() {
    let p = Project::new();
    p.config("[build]\nbackend='nasm'");
    success(&p.build(&["--profile", "debug", "--emit", "assembly"]));
    let before = fs::read_to_string(p.0.join("target/ConfigTest.asm")).unwrap();
    success(&p.build(&["--profile", "release", "--emit", "assembly"]));
    let after = fs::read_to_string(p.0.join("target/ConfigTest.asm")).unwrap();
    assert_ne!(before, after);
    p.config("");
    for profile in ["debug", "release", "size", "portable", "native"] {
        success(&p.build(&["--profile", profile, "--emit", "c"]));
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires NASM and a C linker"]
fn profiles_compile_and_run_and_object_cache_invalidates() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun helper() result:None { print.newline(42); } fun main() { helper(); }",
    )
    .unwrap();
    for profile in [
        "debug",
        "release",
        "performance",
        "size",
        "fast-build",
        "ultra",
        "safe",
        "benchmark",
        "portable",
        "native",
    ] {
        success(&p.build(&["--profile", profile]));
        let output = Command::new(p.0.join("target/ConfigTest"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{profile}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"42\r\n");
    }
    p.config("[build]\nincremental=true\ntimings=true\n");
    success(&p.build(&[]));
    let second = p.build(&[]);
    success(&second);
    assert!(String::from_utf8_lossy(&second.stderr).contains("object cache hit"));
    fs::write(
        p.0.join("code/main.ad"),
        "fun main() { print.newline(43); }",
    )
    .unwrap();
    let changed = p.build(&[]);
    success(&changed);
    assert!(!String::from_utf8_lossy(&changed.stderr).contains("object cache hit"));
    let output = Command::new(p.0.join("target/ConfigTest"))
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"43\r\n");
    let changed = p.build(&["-O0"]);
    success(&changed);
    assert!(!String::from_utf8_lossy(&changed.stderr).contains("object cache hit"));
    fs::write(p.0.join("target/ConfigTest.o"), b"corrupt cached object").unwrap();
    let repaired = p.build(&["-O0"]);
    success(&repaired);
    assert!(!String::from_utf8_lossy(&repaired.stderr).contains("object cache hit"));
    fs::write(
        p.0.join("code/main.ad"),
        "pack utils; use utils:double; fun main() { print.newline(double(6)); }",
    )
    .unwrap();
    fs::write(
        p.0.join("code/utils.ad"),
        "pub fun double(value:int) result:int { result=value*2; }",
    )
    .unwrap();
    success(&p.build(&[]));
    fs::write(
        p.0.join("code/utils.ad"),
        "pub fun double(value:int) result:int { result=value*3; }",
    )
    .unwrap();
    let dependency = p.build(&[]);
    success(&dependency);
    assert!(!String::from_utf8_lossy(&dependency.stderr).contains("object cache hit"));
    let output = Command::new(p.0.join("target/ConfigTest"))
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"18\r\n");
}
#[test]
fn rejects_invalid_types_cpu_features_and_conflicting_flags() {
    let p = Project::new();
    for text in [
        "[target]\navx2=true",
        "[target]\npointer-width=32",
        "[target]\nendianness='big'",
        "[diagnostics]\ndebug='yes'",
        "[build]\njobs=0",
        "[build]\nprofile=42",
        "[build]\ntarget='x86_64-unknown-linux-musl'\n[linker]\ndynamic=true",
        "[linker]\nargs=['-Wl,-z,execstack']\n[security]\nnx=true",
        "[linker]\npie=true",
        "[security]\noverflow-checks=false",
        "[linker]\nstatic=true\ndynamic=true",
        "[profile.unused]\ninlining='false'",
        "[profile.unused]\nopt-level=0\ninlining=true",
        "[profile.unused]\nconstant-folding=false",
    ] {
        p.config(text);
        assert!(!p.build(&["--print-config"]).status.success(), "{text}");
    }
    p.config("[build]\nbackend='c'\n[profile.dev]\npeephole=true");
    assert!(!p.build(&["--print-config"]).status.success());
    let foreign = if cfg!(target_arch = "aarch64") {
        "x86_64-unknown-linux-gnu"
    } else {
        "aarch64-unknown-linux-gnu"
    };
    p.config("");
    assert!(
        !p.build(&[
            "--target",
            foreign,
            "--target-cpu",
            "native",
            "--print-config"
        ])
        .status
        .success()
    );
    for args in [
        vec!["-O0", "--opt-level", "2"],
        vec!["--profile"],
        vec!["--profile", "missing"],
        vec!["--lto", "fat"],
    ] {
        assert!(!p.build(&args).status.success(), "{args:?}");
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[ignore = "requires NASM, a C linker, and readelf"]
fn linker_security_options_reach_the_real_linker() {
    let p = Project::new();
    p.config("[linker]\nmode='gnu'\nrelro=true\nimmediate-binding=true\n[security]\nnx=true\n");
    success(&p.build(&[]));
    let output = Command::new("readelf")
        .args(["-l", "-d"])
        .arg(p.0.join("target/ConfigTest"))
        .output()
        .unwrap();
    let text = success(&output);
    assert!(text.contains("GNU_RELRO"), "{text}");
    assert!(text.contains("BIND_NOW"), "{text}");
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .arg("build")
        .arg(&p.0)
        .args(["--linker", "lld"])
        .env("PATH", "")
        .env("ADAMANTIUM_NASM", "/usr/bin/nasm")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("requested linker 'ld.lld' is unavailable")
    );
}
#[test]
fn rejects_backend_output_mismatches_and_an_active_build_lock() {
    let p = Project::new();
    p.config("[build]\nbackend='nasm'\n[diagnostics]\nemit='c'\n");
    assert!(!p.build(&["--print-config"]).status.success());
    p.config("");
    fs::create_dir(p.0.join("target")).unwrap();
    fs::write(p.0.join(".adamantium-build-lock"), "another build").unwrap();
    let output = p.build(&["--emit", "c"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("another build"));
}
#[cfg(target_arch = "x86_64")]
#[test]
fn inlining_switch_changes_real_generated_assembly() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun helper() result:None { print.newline(7); } fun main() { helper(); }",
    )
    .unwrap();
    p.config("[build]\nbackend='nasm'\n[profile.custom]\ninherits='release'\ninlining=false\n");
    success(&p.build(&["--profile", "custom", "--emit", "assembly"]));
    let calls = fs::read_to_string(p.0.join("target/ConfigTest.asm")).unwrap();
    assert_eq!(
        calls
            .lines()
            .filter(|line| line.starts_with("ad_fun_") && line.ends_with(':'))
            .count(),
        2
    );
    p.config("[build]\nbackend='nasm'\n[profile.custom]\ninherits='release'\ninlining=true\n");
    success(&p.build(&["--profile", "custom", "--emit", "assembly"]));
    let inlined = fs::read_to_string(p.0.join("target/ConfigTest.asm")).unwrap();
    assert_eq!(
        inlined
            .lines()
            .filter(|line| line.starts_with("ad_fun_") && line.ends_with(':'))
            .count(),
        1
    );
}

#[test]
fn settings_heading_profiles_and_gc_control_generated_code() {
    let p = Project::new();
    fs::remove_file(p.0.join("project.toml")).unwrap();
    fs::write(p.0.join("settings.toml"), "[heading]\nname='SettingsTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n[dev]\ngarbage-collector='none'\n[release]\ngarbage-collector='normal'\n").unwrap();
    let dev = success(&p.build(&["--print-config"]));
    assert!(dev.contains("profile = \"dev\""));
    assert!(dev.contains("garbage-collector = \"none\""));
    let release = success(&p.build(&["--release", "--print-config"]));
    assert!(release.contains("profile = \"release\""));
    assert!(release.contains("garbage-collector = \"normal\""));
    success(&p.build(&["--emit", "c"]));
    let directory = p.0.join("target");
    fn generated_c(directory: &std::path::Path) -> PathBuf {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                return generated_c(&path);
            }
            if path.extension().is_some_and(|ext| ext == "c") {
                return path;
            }
        }
        panic!("missing generated C");
    }
    let source = generated_c(&directory);
    assert!(
        !fs::read_to_string(&source)
            .unwrap()
            .contains(" ad_gc_collect();")
    );
    success(&p.build(&["--release", "--emit", "c"]));
    assert!(
        fs::read_to_string(source)
            .unwrap()
            .contains(" ad_gc_collect();")
    );
}

#[test]
fn garbage_collector_requires_a_known_string_mode() {
    let p = Project::new();
    let defaults = success(&p.build(&["--print-config"]));
    assert!(defaults.contains("garbage-collector = \"ownership\""));
    for value in ["true", "false", "42", "'unknown'"] {
        p.config(&format!("[profile.dev]\ngarbage-collector={value}\n"));
        let output = p.build(&["--print-config"]);
        assert!(!output.status.success(), "accepted {value}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("garbage-collector"));
    }
}

#[test]
fn custom_top_level_profiles_and_optional_gc() {
    let p = Project::new();
    let heading = "[heading]\nname='Custom'\nversion='1.0.0'\ndescription=''\nauthors=[]\n";
    fs::write(p.0.join("settings.toml"), format!("{heading}\n[example_build_setting]\nopt-level=2\n\n[collected]\ninherits='example_build_setting'\ngarbage-collector='normal'\n")).unwrap();
    for args in [
        vec!["--print-config"],
        vec!["--example_build_setting", "--print-config"],
        vec!["--profile", "example_build_setting", "--print-config"],
    ] {
        let output = success(&p.build(&args));
        assert!(output.contains("garbage-collector = \"ownership\""));
        if args.len() > 1 {
            assert!(output.contains("opt-level = \"2\""));
        }
    }
    let collected = success(&p.build(&["--collected", "--print-config"]));
    assert!(collected.contains("garbage-collector = \"normal\""));
    assert!(collected.contains("opt-level = \"2\""));
    assert!(
        !p.build(&["--missing_profile", "--print-config"])
            .status
            .success()
    );
    assert!(
        !p.build(&["--release", "--example_build_setting", "--print-config"])
            .status
            .success()
    );
    fs::write(p.0.join("settings.toml"), heading).unwrap();
    for args in [vec!["--print-config"], vec!["--release", "--print-config"]] {
        assert!(success(&p.build(&args)).contains("garbage-collector = \"ownership\""));
    }
}

#[test]
fn analysis_policies_resolve_in_existing_profiles_and_validate_every_value() {
    let p = Project::new();
    analysis_config(
        &p,
        "[dev]\non-memory-leak='abort'\non-unsafe-code='pass'\n[release]\non-memory-leak='warning'\non-unsafe-code='abort'\n[ex_setting]\non-memory-leak='pass'\non-unsafe-code='warning'\n",
    );
    for (args, leak, unsafe_code) in [
        (vec!["--print-config"], "abort", "pass"),
        (vec!["--release", "--print-config"], "warning", "abort"),
        (vec!["--ex_setting", "--print-config"], "pass", "warning"),
    ] {
        let output = success(&p.build(&args));
        assert!(output.contains(&format!("on-memory-leak = \"{leak}\"")));
        assert!(output.contains(&format!("on-unsafe-code = \"{unsafe_code}\"")));
    }
    for key in ["on-memory-leak", "on-unsafe-code"] {
        for value in ["'invalid'", "true", "3", "'ABORT'"] {
            analysis_config(&p, &format!("[unused_profile]\n{key}={value}\n"));
            let output = p.build(&["--print-config"]);
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains(key));
        }
    }
}

#[test]
fn allocation_retention_policies_run_before_emission_on_both_backends() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun main() { var items = List[1, 2]; items = List[3, 4]; }",
    )
    .unwrap();
    for args in [vec!["--emit", "assembly"], vec!["--emit", "c"]] {
        for policy in ["abort", "warning", "pass"] {
            analysis_config(
                &p,
                &format!("[dev]\non-memory-leak='{policy}'\non-unsafe-code='abort'\n"),
            );
            let output = p.build(&args);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.success(), policy != "abort", "{stderr}");
            assert_eq!(
                stderr.contains("potential memory leak detected"),
                policy != "pass",
                "{stderr}"
            );
            if policy == "warning" {
                assert!(stderr.contains("warning[E0401]"), "{stderr}");
            }
            if policy == "abort" {
                assert!(stderr.contains("error[E0401]"), "{stderr}");
            }
        }
        analysis_config(
            &p,
            "[dev]\non-memory-leak='abort'\ngarbage-collector='normal'\n",
        );
        let output = p.build(&args);
        success(&output);
        assert!(!String::from_utf8_lossy(&output.stderr).contains("E0401"));
    }
}

fn analysis_config(project: &Project, body: &str) {
    let body = if body.contains("garbage-collector=") {
        body.to_owned()
    } else {
        body.replace("[dev]\n", "[dev]\ngarbage-collector='none'\n")
            .replace("[release]\n", "[release]\ngarbage-collector='none'\n")
    };
    fs::write(
        project.0.join("settings.toml"),
        format!(
            "[heading]\nname='ConfigTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n{body}"
        ),
    )
    .unwrap();
}

#[test]
fn configured_profiles_apply_analysis_before_emission_and_preserve_checked_offsets() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun main() { var items=List[1]; items=List[2]; }",
    )
    .unwrap();
    analysis_config(
        &p,
        "[dev]\non-memory-leak='abort'\non-unsafe-code='pass'\n[release]\non-memory-leak='warning'\non-unsafe-code='abort'\n[ex_setting]\ninherits='release'\non-memory-leak='pass'\non-unsafe-code='warning'\n",
    );
    for (profile, succeeds, diagnostic) in [
        (None, false, true),
        (Some("--release"), true, true),
        (Some("--ex_setting"), true, false),
    ] {
        let mut args = vec!["--emit", "c"];
        args.extend(profile);
        let output = p.build(&args);
        assert_eq!(
            output.status.success(),
            succeeds,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).contains("E0401"),
            diagnostic
        );
    }
    fs::write(p.0.join("code/main.ad"), "fun main() { var x=1; var alias=x.as_variable; var address=x.offset; print.newline(address.by_offset); }").unwrap();
    for mode in ["abort", "warning", "pass"] {
        analysis_config(
            &p,
            &format!("[dev]\non-memory-leak='abort'\non-unsafe-code='{mode}'\n"),
        );
        let output = p.build(&["--emit", "c"]);
        success(&output);
        assert!(!String::from_utf8_lossy(&output.stderr).contains("unsafe code"));
    }
}

#[test]
fn foreign_language_suggestions_can_be_disabled() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        "fun main(){ let mut count = 1; }",
    )
    .unwrap();
    project.config("[diagnostics]\nforeign_language_suggestions=true\n");
    let enabled = project.build(&[]);
    assert!(!enabled.status.success());
    assert!(String::from_utf8_lossy(&enabled.stderr).contains("E114"));
    project.config("[diagnostics]\nforeign_language_suggestions=false\n");
    let disabled = project.build(&[]);
    assert!(!disabled.status.success());
    let stderr = String::from_utf8_lossy(&disabled.stderr);
    assert!(!stderr.contains("E114"), "{stderr}");
    assert!(!stderr.contains("configuration:"), "{stderr}");
}

#[test]
fn check_honors_foreign_language_configuration() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        "fun main(){ let mut count = 1; }",
    )
    .unwrap();
    project.config("[diagnostics]\nforeign_language_suggestions=false\n");
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .arg("check")
        .arg(&project.0)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(!stderr.contains("E114"), "{stderr}");
}

#[test]
fn reading_hint_configuration_does_not_enable_build_only_analysis_in_check() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        "fun main(){ var items=List[1,2]; items=List[3,4]; }",
    )
    .unwrap();
    project.config(
        "[dev]\non-memory-leak='abort'\n[diagnostics]\nforeign_language_suggestions=false\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .arg("check")
        .arg(&project.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn gc_modes_control_native_collection_and_root_registration() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun main() { for i in 0..3 { var values=List[i]; print.newline(values[0]); } }",
    )
    .unwrap();
    for mode in ["none", "normal"] {
        p.config(&format!("[profile.dev]\ngarbage-collector='{mode}'\n"));
        let output = success(&p.build(&["--emit", "assembly"]));
        let path = output.trim().strip_prefix("Built ").unwrap();
        let assembly = fs::read_to_string(path).unwrap();
        for operation in ["collect", "enter", "leave"] {
            let calls = assembly.lines().any(|line| {
                let line = line.trim();
                line == format!("call ad_gc_{operation}")
                    || line == format!("call ad_linux_gc_{operation}")
            });
            assert_eq!(calls, mode == "normal", "{mode}: {operation}");
        }
    }
}

#[test]
fn ownership_is_the_default_for_missing_empty_and_inherited_settings() {
    let p = Project::new();
    for config in [
        None,
        Some(""),
        Some("[profile.dev]\nopt-level=0\n"),
        Some(
            "[profile.base]\nopt-level=2\n[profile.child]\ninherits='base'\n[build]\nprofile='child'\n",
        ),
    ] {
        if let Some(config) = config {
            p.config(config);
        }
        let output = success(&p.build(&["--print-config"]));
        assert!(
            output.contains("garbage-collector = \"ownership\""),
            "{output}"
        );
    }
    p.config("[profile.base]\ngarbage-collector='normal'\n[profile.child]\ninherits='base'\n");
    let inherited = success(&p.build(&["--profile", "child", "--print-config"]));
    assert!(inherited.contains("garbage-collector = \"normal\""));
    for mode in ["ownership", "normal", "none"] {
        let overridden = success(&p.build(&[
            "--profile",
            "child",
            "--garbage-collector",
            mode,
            "--print-config",
        ]));
        assert!(overridden.contains(&format!("garbage-collector = \"{mode}\"")));
    }
    assert!(
        !p.build(&["--garbage-collector", "unknown", "--print-config"])
            .status
            .success()
    );
}

#[test]
fn new_and_initialized_projects_inherit_ownership_without_a_mode_setting() {
    for initialize in [false, true] {
        let p = Project::new();
        let directory = p.0.join("FreshProject");
        if initialize {
            fs::create_dir(&directory).unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg(if initialize { "init" } else { "new" })
            .arg(&directory)
            .output()
            .unwrap();
        success(&output);
        let settings = fs::read_to_string(directory.join("settings.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        for profile in ["dev", "release"] {
            assert!(settings[profile].get("garbage-collector").is_none());
            let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&directory)
                .args(["--profile", profile, "--print-config"])
                .output()
                .unwrap();
            assert!(success(&output).contains("garbage-collector = \"ownership\""));
        }
    }
}

#[test]
fn both_native_emitters_use_the_selected_memory_mode_without_fallback() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "fun main() { for i in 0..3 { var values=List[i]; print.newline(values[0]); } }",
    )
    .unwrap();
    for mode in [None, Some("ownership"), Some("normal"), Some("none")] {
        let ownership = mode.is_none() || mode == Some("ownership");
        for emit in ["c", "assembly"] {
            let mut args = vec!["--emit", emit, "-O0"];
            if let Some(mode) = mode {
                args.extend(["--garbage-collector", mode]);
            }
            let output = success(&p.build(&args));
            let source = fs::read_to_string(output.trim().strip_prefix("Built ").unwrap()).unwrap();
            if emit == "c" {
                assert_eq!(source.contains("size_t owner=ad_owned_enter();"), ownership);
                assert_eq!(source.contains(" ad_gc_collect();"), mode == Some("normal"));
                assert_eq!(source.contains("ad_owned_exit(0)"), ownership);
            } else {
                let body = source.split("ad_cli_main:").nth(1).unwrap();
                assert_eq!(
                    body.lines().any(|line| matches!(
                        line.trim(),
                        "call ad_owned_enter" | "call ad_linux_owned_enter"
                    )),
                    ownership
                );
                assert_eq!(
                    body.lines().any(|line| matches!(
                        line.trim(),
                        "call ad_gc_collect" | "call ad_linux_gc_collect"
                    )),
                    mode == Some("normal")
                );
            }
        }
    }
}

#[test]
fn default_ownership_rejects_unsupported_programs_in_build_check_and_run() {
    let p = Project::new();
    fs::write(
        p.0.join("code/main.ad"),
        "class Item(pub value:int) {} fun main() { var x=List[Item(value=0)]; for i in 0..2 { x=List[Item(value=i)]; } print.newline(x); }",
    )
    .unwrap();
    for command in ["build", "check", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg(command)
            .arg(&p.0)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("ownership mode") && error.contains("heap assignment can escape"),
            "{command}: {error}"
        );
    }
    for mode in ["normal", "none"] {
        p.config(&format!("[profile.dev]\ngarbage-collector='{mode}'\n"));
        success(&p.build(&["--emit", "c"]));
        let checked = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("check")
            .arg(&p.0)
            .output()
            .unwrap();
        success(&checked);
        let overridden = p.build(&["--garbage-collector", "ownership", "--emit", "c"]);
        assert!(!overridden.status.success());
        assert!(String::from_utf8_lossy(&overridden.stderr).contains("ownership mode"));
    }
}

#[test]
fn contracts_check_generic_functions_on_each_normal_return() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        r#"
fun checked<T:integer+numeric>(n:T) out:T
    requires(n >= 0) ensures(out > 0) {
    out=n;
    if n==0 { return out; }
    out=n-1;
}
fun main(n:int) { print.newline(checked<int>(n)); }
"#,
    )
    .unwrap();
    for level in ["-O0", "-O3"] {
        success(&project.build(&[level]));
        for (n, expected) in [
            ("-1", "precondition"),
            ("0", "postcondition"),
            ("1", "postcondition"),
            ("3", ""),
        ] {
            let output = Command::new(
                project
                    .0
                    .join("target")
                    .join(format!("ConfigTest{}", std::env::consts::EXE_SUFFIX)),
            )
            .args(["--n", n])
            .output()
            .unwrap();
            assert_eq!(
                output.status.success(),
                expected.is_empty(),
                "{level} {n}: {output:?}"
            );
            if expected.is_empty() {
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "2");
            } else {
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains(expected),
                    "{output:?}"
                );
            }
        }
    }
}

#[test]
fn rejects_invalid_contracts_and_bounds() {
    let project = Project::new();
    for (signature, expected) in [
        ("fun f(n:int) out:int requires(out==0)", "not initialized"),
        ("fun f(n:int) out:int ensures(out)", "bool"),
        ("fun f(n:int) out:int ensures(missing)", "missing"),
        (
            "fun f<T:integer+integer>(n:T) out:T",
            "duplicate generic constraint",
        ),
    ] {
        fs::write(
            project.0.join("code/main.ad"),
            format!("{signature} {{ out=n; }} fun main() {{}}"),
        )
        .unwrap();
        let output = project.build(&[]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{output:?}"
        );
    }
}

#[test]
fn emits_objects_for_each_configured_target() {
    let project = Project::new();
    let heading = "[heading]\nname='ConfigTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n";
    let settings = project.0.join("settings.toml");
    fs::write(&settings, format!("{heading}[dev]\ncompileto=['linux-x86-64-gnu','win11-x86-64']\ncompiled_assets_dir='artifacts'\n")).unwrap();
    success(&project.build(&["--emit", "object"]));
    let objects = project.0.join("artifacts");
    let linux = fs::read(objects.join("x86_64-unknown-linux-gnu/ConfigTest.o")).unwrap();
    let windows = fs::read(objects.join("x86_64-pc-windows-msvc/ConfigTest.obj")).unwrap();
    assert!(linux.starts_with(b"\x7fELF"));
    assert!(windows.starts_with(&[0x64, 0x86]));
    for (targets, diagnostic) in [
        ("[]", "nonempty"),
        ("['unknown']", "unsupported target"),
        ("['auto','auto']", "duplicate"),
        ("[5]", "strings"),
    ] {
        fs::write(&settings, format!("{heading}[dev]\ncompileto={targets}\n")).unwrap();
        let output = project.build(&["--print-config"]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(diagnostic),
            "{output:?}"
        );
    }
}

#[test]
fn supertrait_bounds_and_default_methods_dispatch_on_concrete_receiver() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        r#"
trait Base { fun value() r:int; }
trait Derived:Base { fun twice() r:int { r=self.value()*2; } }
class Item(pub n:int) implements Derived { pub fun value() r:int { r=self.n; } }
fun evaluate<T:Base+Derived>(v:T) r:int ensures(r>=0) { r=v.twice(); }
fun main() { let item=Item(n=21); print.newline(evaluate<Item>(item)); }
"#,
    )
    .unwrap();
    success(&project.build(&["-O2"]));
    let out = Command::new(
        project
            .0
            .join("target")
            .join(format!("ConfigTest{}", std::env::consts::EXE_SUFFIX)),
    )
    .output()
    .unwrap();
    assert_eq!(success(&out).trim(), "42");
}

#[test]
fn named_arguments_and_defaults_work_for_specializations_and_methods() {
    let project = Project::new();
    let definitions = "class Base(pub n:int) { pub fun add(x:int,y:int=4) r:int { r=self.n+x+y; } } fun calc<T:integer>(a:T,b:T=2,c:T=3) r:T requires(a>0) { r=a*b+c; }";
    let source = project.0.join("code/main.ad");
    fs::write(&source,format!("{definitions} fun main() {{ let n=Base(n=1); print.newline(n.add(y=calc<int>(c=1,a=3),x=2)); }}")).unwrap();
    success(&project.build(&[]));
    let out = Command::new(
        project
            .0
            .join("target")
            .join(format!("ConfigTest{}", std::env::consts::EXE_SUFFIX)),
    )
    .output()
    .unwrap();
    assert_eq!(success(&out).trim(), "10");
    for (args, expected) in [
        ("1,b=2", "mix"),
        ("a=1,a=2", "duplicate"),
        ("x=1", "unknown argument"),
        ("b=1", "missing required"),
    ] {
        fs::write(
            &source,
            format!("{definitions} fun main() {{ print(calc<int>({args})); }}"),
        )
        .unwrap();
        let out = project.build(&[]);
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
    }
}

#[test]
fn comptime_scalar_expressions_are_checked_before_runtime() {
    let project = Project::new();
    let source = project.0.join("code/main.ad");
    fs::write(&source, "fun main() { print.newline(comptime(2*3+1)); }").unwrap();
    success(&project.build(&[]));
    let out = Command::new(
        project
            .0
            .join("target")
            .join(format!("ConfigTest{}", std::env::consts::EXE_SUFFIX)),
    )
    .output()
    .unwrap();
    assert_eq!(success(&out).trim(), "7");
    fs::write(&source, "fun main(n:int) { print.newline(comptime(n+1)); }").unwrap();
    let out = project.build(&[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("runtime value"));
}

#[test]
fn extension_methods_dispatch_without_changing_class_methods() {
    let project = Project::new();
    let source = project.0.join("code/main.ad");
    fs::write(&source, "class Number(pub value:int) {} extension Number { pub fun doubled() result:int { result=self.value*2; } } fun main() { let number=Number(value=21); print.newline(number.doubled()); }").unwrap();
    success(&project.build(&[]));
    let out = Command::new(
        project
            .0
            .join("target")
            .join(format!("ConfigTest{}", std::env::consts::EXE_SUFFIX)),
    )
    .output()
    .unwrap();
    assert_eq!(success(&out).trim(), "42");
    fs::write(&source, "class Number() {} extension Number { pub fun doubled() result:int { result=1; } } extension Number { pub fun doubled() result:int { result=2; } } fun main() {}").unwrap();
    assert!(String::from_utf8_lossy(&project.build(&[]).stderr).contains("ambiguous extension"));
}

#[test]
fn records_reject_missing_fields_and_wrong_field_types() {
    let project = Project::new();
    let source = project.0.join("code/main.ad");
    for (program, expected) in [
        (
            "record Point(x:int,y:int) {} fun main() { let p=Point(x=1); }",
            "requires field 'y'",
        ),
        (
            "record Point(x:int) {} fun main() { let p=Point(x=true); }",
            "type",
        ),
    ] {
        fs::write(&source, program).unwrap();
        let output = project.build(&[]);
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{output:?}"
        );
    }
}

#[test]
fn record_fields_are_immutable() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        "record Point(x:int) {} fun main() { var p=Point(x=1); p.x=2; }",
    )
    .unwrap();
    let output = project.build(&[]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("fields cannot be reassigned"),
        "{output:?}"
    );
}

#[test]
fn record_match_requires_fallback() {
    let project = Project::new();
    fs::write(
        project.0.join("code/main.ad"),
        "record Point(x:int) {} fun main() { let p=Point(x=1); match p { Point(x=1) => {} } }",
    )
    .unwrap();
    let output = project.build(&[]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("requires a '_' branch"),
        "{output:?}"
    );
}
