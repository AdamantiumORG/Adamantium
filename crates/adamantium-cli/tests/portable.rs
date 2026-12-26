use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str, source: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("adamantium-portable-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        // This fixture exercises features beyond the current ownership subset.
        fs::write(
            root.join("Adamantium.toml"),
            "[profile.dev]\ngarbage-collector='none'\n",
        )
        .unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Portable'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(root.join("code/main.ad"), source).unwrap();
        Self(root)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn portable_constants_do_not_require_gcc_constant_macros() {
    let project = Project::new(
        "constants",
        "fun main() { print.newline(18446744073709551615:u64); print.newline(-9223372036854775808:i64); }",
    );
    let emitted = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args([
            "build",
            project.0.to_str().unwrap(),
            "--target",
            "aarch64-apple-darwin",
            "--emit",
            "c",
        ])
        .output()
        .unwrap();
    assert!(
        emitted.status.success(),
        "{}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    // Apple Clang does not provide GCC's function-like __UINT64_C macro.
    let compiled = Command::new("clang")
        .args([
            "--target=aarch64-apple-darwin",
            "-std=c11",
            "-Werror",
            "-U__UINT64_C",
            "-fsyntax-only",
        ])
        .arg(project.0.join("target/aarch64-apple-darwin/Portable.c"))
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

#[test]
fn cross_compiles_language_to_each_target_object_format() {
    let project = Project::new(
        "objects",
        r#"fun twice(a:int) r:int { r=a*2; } fun main() { var text=input("Name: "); print.newline(text); var items=List[2,3]; for item in items { print.newline(twice(item)); } }"#,
    );
    // Object emission must not depend on host libc headers or a target SDK.
    let headers = project.0.join("headers");
    fs::create_dir_all(&headers).unwrap();
    for header in ["stdint.h", "stddef.h"] {
        fs::write(
            headers.join(header),
            "#error unexpected system header dependency\n",
        )
        .unwrap();
    }
    for (triple, extension, magic, machine_offset, machine) in [
        (
            "aarch64-unknown-linux-gnu",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\xb7\x00"[..],
        ),
        (
            "aarch64-pc-windows-msvc",
            "obj",
            &b"\x64\xaa"[..],
            0,
            &b"\x64\xaa"[..],
        ),
        (
            "aarch64-apple-darwin",
            "o",
            &b"\xcf\xfa\xed\xfe"[..],
            4,
            &b"\x0c\x00\x00\x01"[..],
        ),
        (
            "x86_64-unknown-linux-gnu",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\x3e\x00"[..],
        ),
        (
            "aarch64-unknown-linux-musl",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\xb7\x00"[..],
        ),
        (
            "x86_64-unknown-linux-musl",
            "o",
            &b"\x7fELF"[..],
            18,
            &b"\x3e\x00"[..],
        ),
        (
            "x86_64-pc-windows-msvc",
            "obj",
            &b"\x64\x86"[..],
            0,
            &b"\x64\x86"[..],
        ),
        (
            "x86_64-apple-darwin",
            "o",
            &b"\xcf\xfa\xed\xfe"[..],
            4,
            &b"\x07\x00\x00\x01"[..],
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_NASM", "adamantium-no-nasm-installed")
            .env("CPATH", &headers)
            .args([
                "build",
                project.0.to_str().unwrap(),
                "--target",
                triple,
                "--emit",
                "object",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{triple}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(
            project
                .0
                .join(format!("target/{triple}/Portable.{extension}")),
        )
        .unwrap();
        assert!(bytes.starts_with(magic), "wrong container for {triple}");
        assert_eq!(
            &bytes[machine_offset..machine_offset + machine.len()],
            machine,
            "wrong machine for {triple}"
        );
    }
}

#[test]
fn rejects_unknown_targets_before_invoking_tools() {
    let project = Project::new("unknown", "fun main() {}");
    let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args([
            "build",
            project.0.to_str().unwrap(),
            "--target",
            "not-a-target",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported target"));
}

#[test]
fn portable_strings_arguments_and_errors_preserve_runtime_behavior() {
    let project = Project::new(
        "runtime",
        r#"
fun main(number:int) {
    print.newline("");
    print.newline("żółw 🦀");
    print.newline(number);
    var failed=try { var items=List[1,2]; print.newline(items[3]); };
    print.newline(failed);
    print.newline("continued");
}
"#,
    );
    for level in ["-O0", "-O1", "-O2", "-Os"] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_BACKEND", "c")
            .args(["build", project.0.to_str().unwrap(), level])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{level}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let executable = project.0.join(if cfg!(windows) {
            "target/Portable.exe"
        } else {
            "target/Portable"
        });
        let result = Command::new(&executable)
            .args(["--number", "42"])
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&result.stdout),
            "\r\nżółw 🦀\r\n42\r\nAdamantium runtime error at line 6: List index 3 is out of bounds for length 2\r\ncontinued\r\n"
        );
        let missing = Command::new(&executable).output().unwrap();
        assert_eq!(missing.status.code(), Some(2));
    }
}

#[test]
#[cfg(target_os = "linux")]
fn portable_reuses_temporary_storage_between_statements() {
    let source = format!(
        "fun main() {{ var total=0; {} print.newline(total); }}",
        "total=total+1;".repeat(2000)
    );
    let project = Project::new("stack", &source);
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_BACKEND", "c")
        .args(["build", project.0.to_str().unwrap(), "-O0"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let result = Command::new("prlimit")
        .args(["--stack=131072", "--"])
        .arg(project.0.join("target/Portable"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"2000\r\n");
}

#[test]
fn portable_executable_keeps_wasm_packages_after_source_is_removed() {
    let project = Project::new(
        "package",
        "pack ProjectTools; use ProjectTools:ping; fun main() { print.newline(ping()); }",
    );
    fs::create_dir_all(project.0.join("local")).unwrap();
    fs::write(
        project.0.join("requirement.toml"),
        "[packages]\n\"./local/tools.wasm\" = \"ProjectTools\"\n",
    )
    .unwrap();
    fs::write(project.0.join("local/tools.toml"),"[package]\nname='InternalName'\nversion='1.0.0'\nabi='wasi-command-v1'\n[functions.ping]\nparameters=[]\nresult='string'\n").unwrap();
    fs::write(
        project.0.join("local/tools.wasm"),
        wat::parse_str("(module (func (export \"_start\")))").unwrap(),
    )
    .unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_BACKEND", "c")
        .args(["build", project.0.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::remove_dir_all(project.0.join("local")).unwrap();
    let result = Command::new(project.0.join(if cfg!(windows) {
        "target/Portable.exe"
    } else {
        "target/Portable"
    }))
    .current_dir(std::env::temp_dir())
    .output()
    .unwrap();
    assert_eq!(
        result.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"\r\n");
}

#[test]
fn emits_c_without_native_tools_and_builds_explicit_host_executable() {
    let project = Project::new("explicit", "fun main() { print.newline(42); }");
    let triple = if cfg!(target_os = "windows") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-apple-darwin"
        }
    } else if cfg!(target_env = "musl") {
        if cfg!(target_arch = "aarch64") {
            "aarch64-unknown-linux-musl"
        } else {
            "x86_64-unknown-linux-musl"
        }
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let emitted = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env("ADAMANTIUM_CC", "no-c-compiler-installed")
        .args([
            "build",
            project.0.to_str().unwrap(),
            "--target",
            triple,
            "--emit",
            "c",
        ])
        .output()
        .unwrap();
    assert!(
        emitted.status.success(),
        "{}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    assert!(
        project
            .0
            .join(format!("target/{triple}/Portable.c"))
            .is_file()
    );
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .args(["build", project.0.to_str().unwrap(), "--target", triple])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let output = Command::new(project.0.join(format!(
        "target/{triple}/Portable{}",
        if cfg!(windows) { ".exe" } else { "" }
    )))
    .output()
    .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"42\r\n");
}

#[test]
fn cross_linking_requires_a_target_runtime_instead_of_using_the_host_runtime() {
    let project = Project::new("runtime-guard", "fun main() {}");
    let triple = if cfg!(target_os = "windows") {
        "aarch64-unknown-linux-gnu"
    } else {
        "aarch64-pc-windows-msvc"
    };
    let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
        .env_remove("ADAMANTIUM_RUNTIME")
        .args(["build", project.0.to_str().unwrap(), "--target", triple])
        .output()
        .unwrap();
    assert!(!built.status.success());
    assert!(
        String::from_utf8_lossy(&built.stderr).contains("ADAMANTIUM_RUNTIME"),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn console_input_and_std_io_run_on_both_backends() {
    use std::{io::Write, process::Stdio};
    let project = Project::new(
        "console-input",
        r#"
pack std/io;
use std/io:[read_line,read,write,writeln];
fun main() {
    var first=input("Name: ");
    var second=read_line();
    var third=read("Next: ");
    write(first);
    writeln(second);
    print.newline(third);
    print.newline(input());
    print.newline(input());
}
"#,
    );
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let mut child = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all("Żółw  \r\n\nhello\nlast".as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                "Name: Next: Żółw  \r\nhello\r\nlast\r\n\r\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn input_errors_can_be_handled_with_try() {
    use std::{io::Write, process::Stdio};
    let project = Project::new(
        "console-errors",
        r#"fun main() {
        var error=try { var line=input(); };
        if error != None { print.newline("caught"); }
        print.newline("done");
    }"#,
    );
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&project.0)
            .env("ADAMANTIUM_BACKEND", backend)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let mut child = Command::new(project.0.join(if cfg!(windows) {
            "target/Portable.exe"
        } else {
            "target/Portable"
        }))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        child.stdin.take().unwrap().write_all(b"\xff\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"caught\r\ndone\r\n", "{backend}");
        assert!(output.stderr.is_empty());
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn hash_collections_work_on_both_backends_and_optimization_levels() {
    let project = Project::new(
        "hash-collections",
        r#"
pack std/collections;
use std/collections:[HashMap,HashSet];

enum Color { red, green }
fun mutate(map:HashMap<string,int>) result:None { map.insert("Ada",999); }
fun make() result:HashMap<string,int> {
    var map=HashMap<string,int>();
    map.insert("returned",7);
    result=map;
}
fun main() {
    var map=HashMap<string,int>();
    assert(map.is_empty());
    assert(map.insert("Ada",42));
    assert(not map.insert("A"+"da",43));
    assert(map.len()==1);
    assert(map.get_or("Ada",0)==43);
    assert(map.get("missing")==None);
    assert(map.insert("",0));
    assert(map.get("")!=None);
    assert(map.get_or("missing",-1)==-1);
    assert(map.contains_key("Ada"));
    assert(not map.remove("missing"));
    var copy=map;
    copy.insert("Ada",10);
    assert(map.get_or("Ada",0)==43);
    mutate(map);
    assert(map.get_or("Ada",0)==43);
    var alias=map.as_variable;
    alias.insert("shared",8);
    assert(map.contains_key("shared"));
    var key_count=0;
    for key in map.keys() { assert(map.contains_key(key)); key_count=key_count+1; }
    assert(key_count==3);
    var total=0;
    for value in map.values() { total=total+value; }
    assert(total==51);
    assert(map.remove("Ada"));
    assert(not map.contains_key("Ada"));
    assert(copy.contains_key("Ada"));
    map.clear();
    assert(map.is_empty());
    assert(copy.len()==2);
    var returned=make();
    assert(returned.get_or("returned",0)==7);

    var set=HashSet<string>();
    assert(set.insert("Żółw"));
    assert(not set.insert("Ż"+"ółw"));
    assert(set.contains("Żółw"));
    var set_copy=set;
    assert(set_copy.remove("Żółw"));
    assert(set.contains("Żółw"));
    var n=0;
    for item in set.values() { assert(item=="Żółw"); n=n+1; }
    assert(n==1);
    set.clear();
    assert(set.is_empty());
    assert(not set.remove("Żółw"));

    var numbers=HashMap<int,int>();
    var i=0;
    while i<2000 { assert(numbers.insert(i,i*2)); i=i+1; }
    i=0;
    while i<2000 { assert(numbers.get_or(i,-1)==i*2); i=i+1; }
    i=0;
    while i<1500 { assert(numbers.remove(i)); i=i+1; }
    i=0;
    while i<1500 { assert(numbers.insert(i,i*3)); i=i+1; }
    assert(numbers.length()==2000);
    i=0;
    while i<1500 { assert(numbers.get_or(i,-1)==i*3); i=i+1; }
    var number_copy=numbers;
    i=0;
    while i<2000 { assert(numbers.remove(i)); i=i+1; }
    assert(numbers.is_empty());
    assert(number_copy.len()==2000);

    var lists=HashMap<string,List[List[int]]>();
    var original=List[List[1,2],List[3,4]];
    lists.insert("nested",original);
    original[0][0]=99;
    var stored=lists.get_or("nested",List[]:List[List[int]]);
    assert(stored[0][0]==1);
    stored[0][0]=77;
    var lists_copy=lists;
    lists.clear();
    var still_stored=lists_copy.get_or("nested",List[]:List[List[int]]);
    assert(still_stored[0][0]==1);
    var all_values=lists_copy.values();
    all_values[0][0][0]=88;
    var final_stored=lists_copy.get_or("nested",List[]:List[List[int]]);
    assert(final_stored[0][0]==1);
    assert(lists_copy.get("nested")!=None);

    var optional_values=HashMap<string,Optional[int]>();
    optional_values.insert("none",None);
    optional_values.insert("zero",0);
    assert(optional_values.get("none")!=None);
    assert(optional_values.get_or("none",1)==None);
    assert(optional_values.get_or("zero",None)!=None);
    var optional_copy=optional_values;
    optional_values.clear();
    assert(optional_copy.get("none")!=None);
    var none_values=HashMap<int,None>();
    none_values.insert(1,None);
    assert(none_values.get(1)!=None);
    assert(none_values.get(2)==None);

    var wide=HashMap<string,f128>();
    wide.insert("quad",1.25:f128);
    print.newline(wide.get("quad"));
    var flags=HashMap<bool,string>();
    flags.insert(false,"false");
    flags.insert(true,"true");
    assert(flags.len()==2);
    assert(flags.get_or(false,"")=="false");
    var colors=HashSet<Color>();
    colors.insert(Color.red);
    colors.insert(Color.green);
    assert(colors.len()==2);
    var large=HashMap<i64,u64>();
    large.insert(-9223372036854775808:i64,18446744073709551615:u64);
    assert(large.get_or(-9223372036854775808:i64,0:u64)==(18446744073709551615:u64));

    var held=HashMap<string,List[string]>();
    held.insert("live"+" key",List["live"+" value"]);
    i=0;
    while i<5000 {
        var garbage=List["temporary"+" string"];
        var discarded=HashMap<string,List[string]>();
        discarded.insert("temporary",garbage);
        i=i+1;
    }
    var live=held.get_or("live key",List[]:List[string]);
    assert(live[0]=="live value");
    print.newline("collections ok");
}
"#,
    );
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O1", "-O2", "-Os"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                output.stdout, b"1.25\r\ncollections ok\r\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn random_namespace_runs_on_both_backends() {
    let project = Project::new(
        "random",
        r#"
pack std/random;
use std/random:[choise];
fun main() {
    var i=0;
    while i<200 {
        var unit=rng.random(); assert(unit>=0.0 and unit<1.0);
        var n=rng.random(1,100); assert(n>=1 and n<=100);
        var f=rng.random(1.0,100.0); assert(f>=1.0 and f<=100.0);
        assert(rng.random(-7,-7)== -7);
        assert(rng.pick(100,100)); assert(rng.pick(0,100)==false);
        var b=rng.rng_bool();
        var item=choise(List["a","b"]); assert(item=="a" or item=="b");
        var items=rng.shuffle(List[1,2,3]);
        assert(items[0]+items[1]+items[2]==6);
        assert(items[0]!=items[1] and items[1]!=items[2] and items[0]!=items[2]);
        i=i+1;
    }
    var e=try { rng.random(2,1); }; assert(e!=None);
    var e2=try { rng.pick(2,1); }; assert(e2!=None);
    var e3=try { rng.choise(List[]:List[int]); }; assert(e3!=None);
    print.newline("ok");
}"#,
    );
    for backend in ["c", "nasm"] {
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ok");
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn optional_constructor_preserves_class_lifecycle_on_both_backends() {
    let project = Project::new(
        "optional-constructor",
        r#"
trait Value { fun current() r:int; }
class Child(pub value:int) {}
class Player(pub hp:int,pub &child:Child,pub values:List[List[int]]) implements Value {
    pub fun current() r:int { r=self.hp; }
    fun __change__() { print.newline("change"); }
    fun __remove__() { print.newline("remove"); }
}
class Hook(pub value:int) {
    fun __new__() { print.newline(self.value); }
}
fun log() result:None { print.newline("decorated"); }
#[log]
class Worker() {
    fun __new__() {}
    pub fun run() result:None { print.newline("run"); }
}
fun main() {
    var child=Child(value=7);
    var empty=Player(hp=100,values=List[List[1]]);
    print.newline(empty.child);
    var player=Player(hp=100,child=child,values=List[List[2]]);
    print.newline(player.current());
    print.newline(player.child.value);
    print.newline(player.values[0][0]);
    player.hp=90;
    player.remove;
    var hook=Hook(value=42);
    var worker=Worker();
    worker.run();
}
"#,
    );
    for backend in ["c", "nasm"] {
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert_eq!(
                output.status.code(),
                Some(0),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stderr.is_empty());
            assert_eq!(output.stdout, b"None\r\n100\r\n7\r\n2\r\nchange\r\nremove\r\n42\r\ndecorated\r\ndecorated\r\nrun\r\n", "{backend} {level}");
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn guarded_matches_preserve_evaluation_order_and_fallthrough() {
    let project = Project::new(
        "match-guards",
        r#"
fun value() result:int { print.newline("value"); result=2; }
fun guard() result:bool { print.newline("guard"); result=false; }
fun forbidden() result:bool { result=false; panic("unmatched guard ran"); }
enum Choice { yes, no }
fun main() {
    match value() {
        1 if forbidden() => { print.newline("wrong pattern"); }
        2 if guard() => { print.newline("wrong guard"); }
        2 => { print.newline("hit"); }
        _ => { print.newline("wrong fallback"); }
    }
    match Choice.yes {
        Choice.yes if false => { print.newline("wrong enum guard"); }
        Choice.yes => { print.newline("enum"); }
        Choice.no => {}
    }
    for i in 0..3 {
        match i { 0 if true => { continue; } 1 if true => { break; } _ => {} }
        print.newline("wrong loop");
    }
}
"#,
    );
    for backend in ["c", "nasm"] {
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert_eq!(
                output.status.code(),
                Some(0),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stderr.is_empty());
            assert_eq!(
                output.stdout, b"value\r\nguard\r\nhit\r\nenum\r\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn automatic_list_transfers_and_shared_calls_preserve_value_semantics() {
    let project = Project::new(
        "aom",
        r#"
fun first(values:List[int]) r:int { r=values[0]; }
fun forwarded(values:List[int]) r:int { r=first(values); }
fun modify(values:List[int]) r:int { values[0]=90; r=values[0]; }
fun make(flag:bool) r:List[List[int]] {
    var values=List[List[3]];
    if flag { r=values; return r; }
    r=List[List[4]];
}
fun exercise() r:None {
    var original=List[1,2];
    assert(forwarded(original)==1);
    assert(original[0]==1);
    assert(modify(original)==90);
    assert(original[0]==1);
    var copy=original;
    copy[0]=8;
    assert(original[0]==1);
    var moved=copy;
    assert(moved[0]==8);
    var nested=make(true);
    var nested_copy=nested;
    nested_copy[0][0]=7;
    assert(nested[0][0]==3);
    var final=nested_copy;
    assert(final[0][0]==7);
    var shared=List[5];
    var alias=shared.as_variable;
    var independent=shared;
    independent[0]=6;
    assert(alias[0]==5);
    var address=shared.offset;
    var via_address=address.by_offset;
    assert(via_address[0]==5);
    for i in 0..3 {
        var retained=original;
        retained[0]=i;
        assert(original[0]==1);
        var fresh=List[i];
        var local=fresh;
        assert(local[0]==i);
    }
    for i in 0..600 {
        var temporary=List["temporary"+" value"];
        var transfer=temporary;
        assert(transfer[0]=="temporary value");
    }
    assert(forwarded(original)==1);
}
fun main() {
    exercise();
    var original=List[1];
    var error=try { var snapshot=original; snapshot[0]=9; print.newline(snapshot[8]); };
    assert(error!=None);
    assert(original[0]==1);
    print.newline("aom ok");
}
"#,
    );
    fs::write(
        project.0.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).ends_with("aom ok\r\n"),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn phase2_class_transfers_exclusive_calls_and_error_roots_preserve_semantics() {
    let project = Project::new(
        "aom-phase2",
        r#"
class Item(pub n:int) { fun __remove__() { print.newline(self.n); } }
class Parent(pub &child:Item) {}
class Fail(pub n:int) { fun __new__() { panic("construction failed"); } }
fun read(x:Parent) r:int { r=x.child.n; }
fun wrap(x:Item) r:Optional[Item] { r=x; }
fun change(x:Item) r:int { x.n=9; r=x.n; }
fun change_list(x:List[int]) r:int { x[0]=9; r=x[0]; }
fun overlap(x:List[int], y:List[int]) r:int { x[0]=9; r=y[0]; }
fun classes() r:None {
    var item=Item(n=1);
    assert(change(item)==9);
    assert(item.n==1);
    var independent=item;
    independent.n=2;
    assert(item.n==1);
    var transferred=independent;
    assert(change(transferred)==9);
    var parent=Parent(child=item);
    var moved_parent=parent;
    assert(read(moved_parent)==1);
    var retained=Item(n=11);
    var holder=Parent(child=retained);
    assert(change(retained)==9);
    assert(holder.child.n==11);
    var source=Item(n=13);
    var captured=Parent(child=source);
    var destination=source;
    destination.n=12;
    assert(captured.child.n==13);
    var original=Item(n=1);
    var wrapped=wrap(original);
    original.n=14;
    assert(wrapped.n==1);
    var values=List[Item(n=3)];
    var copy=values;
    var entry=copy[0];
    entry.n=4;
    copy[0]=entry;
    assert(values[0].n==3);
    var moved=copy;
    assert(moved[0].n==4);
    var numbers=List[1];
    assert(overlap(numbers,numbers)==1);
    var last=List[2];
    assert(change_list(last)==9);
    var alias=item.as_variable;
    item.remove;
    assert(alias.n==1);
    alias.remove;
}
fun early(flag:bool) r:int {
    var item=Item(n=5);
    if flag { r=change(item); return r; }
    r=item.n;
}
fun main() {
    classes();
    assert(early(true)==9);
    assert(early(false)==5);
    var live=Parent(child=Item(n=7));
    var error=try { var partial=List[Fail(n=1)]; };
    assert(error!=None);
    var result=List["outer"+" alive",try { panic("caught"); }]:List[Optional[string]];
    assert(result[0]=="outer alive");
    for i in 0..800 { var garbage=List["temporary"+" value"]; }
    assert(read(live)==7);
    print.newline("phase2 ok");
}
"#,
    );
    fs::write(
        project.0.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).ends_with("phase2 ok\r\n"),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).starts_with("1\r\n"),
                "explicit removal must run exactly once: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn ownership_scopes_reclaim_loop_and_exception_storage_without_gc() {
    let project = Project::new(
        "aom-owned",
        r#"
class Item(pub values:List[List[string]],pub n:int) {}
fun consume(values:List[int]) r:int {
    var temporary=List[List["callee"+" buffer"]];
    r=values[0];
}
fun early(flag:bool) r:int {
    var parent=Item(n=7,values=List[List["parent"+" buffer"]]);
    for i in 0..3 {
        var child=List["child"+" buffer"];
        if flag { r=parent.n; return r; }
    }
    r=parent.n;
}
fun moved() r:int {
    var a=List[3]; var b=a;
    var c=Item(n=4,values=List[List["move"+" buffer"]]); var d=c;
    r=b[0]+d.n;
}
fun main() {
    assert(moved()==7);
    var scalar=1; var scalar_alias=scalar.as_variable; scalar_alias=2; assert(scalar==2);
    var list=List[1]; var list_alias=list.as_variable; list_alias[0]=2; assert(list[0]==2);
    var parent=Item(n=3,values=List[List["live"+" parent"]]);
    for i in 0..3000 {
        var source=List[i];
        var destination=source;
        assert(consume(destination)==i);
        assert(destination[0]==i);
        var object=Item(n=i,values=List[List["temporary"+" value"]]);
        var copy=object;
        assert(copy.n==i);
        var error=try {
            var nested=try { var failed=List["first"+" allocation",List["out of bounds"][5]]; };
            assert(nested!=None);
            var partial=Item(n=List[1][3],values=List[List["partial"+" field"]]);
        };
        assert(error!=None);
        if i==1 { continue; }
        if i==2000 { break; }
    }
    var n=0;
    while n<10 { var temporary=List["while"+" value"]; n=n+1; if n==3 { continue; } }
    until n==12 { var temporary=List[n]; n=n+1; }
    loop { var temporary=List[1]; break; }
    for element in List[List[1],List[2]] { var local=element; assert(local[0]>0); }
    assert(early(true)==7);
    assert(early(false)==7);
    assert(parent.values[0][0]=="live parent");
    print.newline("owned ok");
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).ends_with("owned ok\r\n"),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
        let emit = if backend == "c" { "c" } else { "assembly" };
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["build", project.0.to_str().unwrap(), "--emit", emit, "-O0"])
            .env("ADAMANTIUM_BACKEND", backend)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let path = String::from_utf8(build.stdout).unwrap();
        let path = path.trim().strip_prefix("Built ").unwrap();
        let emitted = fs::read_to_string(path).unwrap();
        assert!(emitted.contains("ad_owned_leave"));
        assert!(emitted.contains("ad_owned_exit"));
        assert!(!emitted.contains("call ad_gc_") && !emitted.contains("call ad_linux_gc_"));
        assert!(!emitted.contains(" ad_gc_enter(s,") && !emitted.contains(" ad_gc_collect();"));
    }
}

#[test]
fn ownership_mode_rejects_unproved_lifetimes_and_shared_replacement() {
    for (index, (source, expected)) in [
        (
            "class Item(pub value:int) {} fun main() { var x=List[Item(value=0)]; for i in 0..2 { x=List[Item(value=i)]; } print.newline(x); }",
            "heap assignment can escape",
        ),
        (
            "class Item(pub value:int) {} fun main() { var x=List[Item(value=0)]; for i in 0..2 { x=List[Item(value=i)]; } print.newline(x); }",
            "heap assignment can escape",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let project = Project::new(&format!("owned-reject-{index}"), source);
        fs::write(
            project.0.join("Adamantium.toml"),
            "[profile.dev]\ngarbage-collector='ownership'\non-memory-leak='abort'\n",
        )
        .unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["build", project.0.to_str().unwrap(), "--emit", "c"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{error}");
        assert!(
            !error.contains("E0401"),
            "ownership eligibility must replace retention warnings: {error}"
        );
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn ownership_entry_arguments_explicit_exit_and_unhandled_errors_reclaim_storage() {
    for (index, (source, arguments, status, text)) in [
        ("fun main(text:string) { var values=List[text]; print.newline(values[0]); }", &["--text", "owned argument"][..], 0, "owned argument"),
        ("fun main() { var values=List[\"owned\"+\" value\"]; exit(code=0); }", &[][..], 0, ""),
        ("fun fail(x:List[int]) r:int { var nested=List[List[\"owned\"+\" value\"]]; r=x[8]; } fun main() { var values=List[1]; print.newline(fail(values)); }", &[][..], 2, ""),
    ].into_iter().enumerate() {
        let project = Project::new(&format!("owned-exits-{index}"), source);
        fs::write(project.0.join("Adamantium.toml"), "[profile.dev]\ngarbage-collector='ownership'\n").unwrap();
        for backend in ["c", "nasm"] {
            if backend == "nasm" && std::env::consts::ARCH != "x86_64" { continue; }
            for level in ["-O0", "-O2"] {
                let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                    .args(["build",project.0.to_str().unwrap(),level]).env("ADAMANTIUM_BACKEND",backend).output().unwrap();
                assert!(build.status.success(), "{backend} {level}: {}", String::from_utf8_lossy(&build.stderr));
                let output = Command::new(project.0.join(if cfg!(windows) { "target/Portable.exe" } else { "target/Portable" })).args(arguments).output().unwrap();
                assert_eq!(output.status.code(), Some(status), "{backend} {level}: {}", String::from_utf8_lossy(&output.stderr));
                assert!(!String::from_utf8_lossy(&output.stderr).contains("ownership runtime error"));
                assert!(String::from_utf8_lossy(&output.stdout).contains(text));
                if status != 0 { assert!(String::from_utf8_lossy(&output.stdout).contains("out of bounds") || String::from_utf8_lossy(&output.stderr).contains("out of bounds")); }
            }
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn owned_heap_returns_promote_nested_values_without_gc() {
    let project = Project::new(
        "owned-returns",
        r#"
class GuardedList(pub data:List[int]) {}
class RefItem(pub n:int) {}
class Buffer(pub data:List[List[int]]) {}
class Child(pub data:List[string]) {}
class Parent(pub &child:Child,pub name:string) {}
class Failed(pub data:List[string]) { fun __new__() { panic("construction failed"); } }
class Guard(pub n:int) {
    fun __new__() { assert(self.n>0); }
    fun __change__() { assert(self.n>0); }
}
fun text() r:string { r="returned"+" text"; }
fun nested() r:List[List[string]] { r=List[List[text()]]; }
fun object() r:Parent {
    var values=nested();
    var child=Child(data=values[0]);
    r=Parent(child=child,name="returned"+" parent");
}
fun maybe(flag:bool) r:Optional[Parent] {
    if flag { r=object(); return r; }
    r=None;
}
fun early() r:List[int] {
    for i in 0..10 { r=List[i]; return r; }
    r=List[99];
}
fun carried() r:List[List[int]] {
    var current=List[List[0,0]];
    for i in 0..2000 {
        current=List[List[i,i+1]];
        if i%2==0 { continue; }
        for j in 0..2 { current=List[List[i,j]]; if j==1 { break; } }
    }
    var error=try { current=List[List[2000,2]]; panic("after replace"); };
    assert(error!=None);
    r=current;
}
fun main() {
    var buffer=Buffer(data=List[List[0]]);
    for i in 0..2000 { buffer.data=List[List[i,i+1]]; }
    assert(buffer.data[0][0]==1999);
    var failedwrite=try { buffer.data=List[List[2000]]; panic("after field write"); };
    assert(failedwrite!=None);
    assert(buffer.data[0][0]==2000);
    assert(early()[0]==0);
    assert(carried()[0][0]==2000);
    for i in 0..1000 {
        var value=maybe(true);
        var words=nested();
        var returned_text=text();
        assert(value.child.data[0]=="returned text");
        assert(value.name=="returned parent");
        assert(words[0][0]==returned_text);
        assert(maybe(false)==None);
        var caught=try {
            var inner=try { words=nested(); print.newline(words[9]); };
            assert(inner!=None);
            value=maybe(true);
            returned_text=text();
            print.newline(words[8]);
        };
        assert(caught!=None);
        assert(words[0][0]==returned_text);
        assert(value.child.data[0]==returned_text);
        var succeeded=try { words=nested(); };
        assert(succeeded==None);
        assert(words[0][0]==returned_text);
        var error=try { var kept=object(); print.newline(kept.child.data[4]); };
        assert(error!=None);
    }
    var failed=try { var partial=Failed(data=List[text()]); };
    assert(failed!=None);
    var guarded=Guard(n=1);
    var changed=try { guarded.n=0; };
    assert(changed!=None);
    assert(guarded.n==0);
    assert(checkoffsets());
    var count=0;
    while List[count][0]<3 { count=count+1; }
    until List[count][0]==6 { count=count+1; }
    assert(count==6);
    checkindexreplacement();
    print.newline("returns ok");
}
fun indexafter(e:Optional[string]) r:u64 { r=1; }
fun valueafter(e:Optional[string]) r:int { r=6; }
fun escapinglistreference() r:List[Optional[RefItem]] {
    r=List[None:Optional[RefItem]];
    var caught=try { var local=RefItem(n=77); r[0]=local; panic("escape"); };
    assert(caught!=None);
}
fun checkindexreplacement() r:None {
    var escaped=escapinglistreference();
    assert(escaped[0].n==77);
    var matrix=List[List[0,0],List[1,1]];
    var snapshot=matrix[0];
    for i in 0..20000 { matrix[0]=List[i,i+1]; }
    assert(matrix[0][0]==19999);
    assert(snapshot[0]==0);
    var holder=Buffer(data=List[List[0]]);
    for i in 0..2000 { holder.data[0]=List[i]; }
    assert(holder.data[0][0]==1999);
    var words=List["old"+" value"];
    var prior=words[0];
    words[0]="new"+" value";
    assert(prior=="old value");
    assert(words[0]=="new value");
    var x=List[7,7,7];
    assert(x[indexafter(try { x=List[9]; panic("index"); })]==7);
    assert(x[0]==9);
    x=List[7,7,7];
    x[0]=valueafter(try { x=List[8]; panic("value"); });
    assert(x[0]==8);
    var c=GuardedList(data=List[7,7,7]);
    assert(c.data[indexafter(try { c.data=List[9]; panic("field"); })]==7);
    assert(c.data[0]==9);
}
fun checkoffsets() r:bool {
    var a=1;
    var b=2;
    var p=a.offset;
    if a==1 { p=a.offset; } else { p=b.offset; }
    assert(p.by_offset==1);
    for i in 0..10 {
        var q=a.offset;
        if i%2==0 { q=a.offset; } else { q=b.offset; }
        assert(q.by_offset>0);
    }
    r=true;
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", project.0.to_str().unwrap(), level])
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(String::from_utf8_lossy(&output.stdout).ends_with("returns ok\r\n"));
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn owned_removal_hooks_are_automatic_ordered_and_exactly_once() {
    let project = Project::new(
        "owned-hooks",
        r#"
class Item(pub id:int) { fun __remove__() { print.newline(self.id); } }
class Parent(pub &child:Item) { fun __remove__() { print.newline(100+self.child.id); } }
class Bad(pub &child:Item) { fun __remove__() { panic("destructor failed"); } }
class Broken(pub &child:Item) {
    fun __new__() { panic("construction failed"); }
    fun __remove__() { print.newline("invalid partial destructor"); }
}
class Manual(pub id:int) {
    fun __remove__() { print.newline(self.id); }
    pub fun destroy() r:None { self.__remove__(); }
}
class Empty() { fun __remove__() { print.newline("empty"); } }
class Reader(pub data:List[string]) {
    fun __remove__() {
        var copy=words(self.data);
        assert(copy[0]=="alive");
        assert(self.data[0]=="alive");
    }
}
fun words(value:List[string]) r:List[string] { r=value; }
fun make() r:Item { r=Item(id=7); }
fun failedreturn() r:Item { var bad=Bad(child=Item(id=17)); r=Item(id=18); }
fun alreadyfailed() r:Item { r=Item(id=20); panic("before return"); }
fun main() {
    if true { var scoped=Item(id=3); }
    print.newline("after scope");
    for i in 0..2 {
        var a=Item(id=i);
        var b=Item(id=10+i);
        print.newline("body");
    }
    var failed=try { var bad=Bad(child=Item(id=9)); panic("original failure"); };
    assert(failed!=None);
    print.newline(failed);
    var partial=try { var broken=Broken(child=Item(id=8)); };
    assert(partial!=None);
    var nested=try { var parent=Parent(child=Item(id=2)); };
    assert(nested==None);
    var empty=try { var a=Empty(); var b=Empty(); };
    assert(empty==None);
    var reader=try { var read=Reader(data=List["al"+"ive"]); };
    assert(reader==None);
    var returning=try { var discarded=failedreturn(); };
    assert(returning!=None);
    print.newline("after failed return");
    var failedbefore=try { var discarded=alreadyfailed(); };
    assert(failedbefore!=None);
    var manual=Manual(id=42);
    manual.destroy();
    manual.destroy();
    manual.remove;
    var moved=make();
    moved.remove;
    print.newline("done");
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", project.0.to_str().unwrap(), level])
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let text = String::from_utf8_lossy(&output.stdout).replace('\r', "");
            assert!(
                text.contains("original failure; during destruction:"),
                "{text}"
            );
            let trace = text
                .lines()
                .filter(|line| !line.contains("original failure; during destruction:"))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            assert_eq!(
                trace,
                "3\nafter scope\nbody\n10\n0\nbody\n11\n1\n9\n8\n102\n2\nempty\nempty\n17\n18\nafter failed return\n20\n42\n7\ndone\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn owned_destructor_failure_at_exit_is_reported_after_nested_cleanup() {
    let project = Project::new(
        "owned-drop-error",
        r#"
class Child(pub n:int) { fun __remove__() { print.newline(self.n); } }
class Parent(pub &child:Child) { fun __remove__() { panic("cleanup failed"); } }
fun main() { var value=Parent(child=Child(n=2)); }
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", project.0.to_str().unwrap(), level])
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert_eq!(output.status.code(), Some(2), "{backend} {level}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).replace('\r', ""),
                "2\n"
            );
            assert!(String::from_utf8_lossy(&output.stderr).contains("cleanup failed"));
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn owned_shared_fields_extend_lifetimes_and_order_new_children() {
    let project = Project::new(
        "owned-shared-fields",
        r#"
pack std/random;
class Leaf(pub n:int) {
    fun __remove__() { print.newline(self.n); }
    pub fun destroy() r:None { self.__remove__(); }
}
class Holder(pub &child:Leaf,pub name:string,pub values:List[int]) {
    fun __remove__() { print.newline(self.name); print.newline(self.values[0]); }
}
class Spawner(pub &child:Leaf) {
    fun __remove__() { self.child=Leaf(n=31); print.newline("spawn"); }
}
class Node(pub &next:Node,pub &tail:Node,pub id:int) {
    fun __remove__() { print.newline(self.id); }
}
class Capture(pub &child:Leaf) { fun __remove__() { print.newline("capture"); } }
class NodeCtor(pub &next:NodeCtor,pub id:int) {
    fun __new__() { if self.id==50 { self.next=NodeCtor(next=self,id=51); } }
    fun __remove__() { print.newline(self.id); }
}
fun attach(holder:Capture) r:Leaf { r=Leaf(n=19); holder.child=r; }
fun main() {
    var parent=Holder(child=None,name="parent",values=List[1]);
    var alias=parent;
    parent.name="changed"+" parent";
    parent.values=List[2];
    parent.child=Leaf(n=11);
    assert(alias.name=="parent");
    assert(alias.values[0]==1);
    var escaped=try { var child=Leaf(n=12); parent.child=child; child.destroy(); child.remove; panic("after write"); };
    assert(escaped!=None);
    assert(parent.child.n==12);
    var spawned=try { var spawner=Spawner(child=Leaf(n=30)); };
    assert(spawned==None);
    var cyclic=try {
        var a=Node(next=None,tail=None,id=40);
        var b=Node(next=None,tail=None,id=41);
        a.next=b;
        b.next=a;
        a.tail=Node(next=None,tail=None,id=42);
    };
    assert(cyclic==None);
    var constructed=try { var c=NodeCtor(next=None,id=50); };
    assert(constructed==None);
    var returned=try {
        var capture=Capture(child=None);
        var value=attach(capture);
        assert(capture.child==None);
        assert(value.n==19);
        print.newline("returned");
    };
    assert(returned==None);
    var selected=try {
        var items=List[Leaf(n=60)];
        var chosen=rng.choise(items);
        chosen.destroy();
        var ignored=items[0].destroy();
        assert(items[0].n==60);
        print.newline("chosen");
    };
    assert(selected==None);
    print.newline("done");
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", project.0.to_str().unwrap(), level])
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).replace('\r', ""),
                "spawn\n31\n30\n41\n40\n42\n50\n51\n50\nreturned\n19\ncapture\n19\ncapture\n60\nchosen\n60\ndone\nparent\n1\nchanged parent\n2\n12\n11\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn owned_failed_returns_track_destructor_mutation_and_publication() {
    let project = Project::new(
        "owned-return-publication",
        r#"
class Result(pub &child:Result,pub id:int) {
    fun __remove__() {
        if self.child!=None { assert(self.child.id>0); }
        print.newline(self.id);
    }
}
class Container(pub &saved:Result) { fun __remove__() { print.newline("container"); } }
class Guard(pub &result:Result,pub &publish:Container) {
    fun __remove__() {
        self.result.child=Result(child=self.result,id=82);
        if self.publish!=None { self.publish.saved=self.result; }
        panic("return cleanup failed");
    }
}
class Destroying(pub &target:Destroying,pub &value:Destroying,pub id:int) {
    fun __remove__() {
        if self.id==90 { self.target.value=self; }
        print.newline(self.id);
    }
}
fun produce(target:Optional[Container]) r:Result {
    r=Result(child=None,id=80);
    var guard=Guard(result=r,publish=target);
}
fun main() {
    var private=try { var discarded=produce(None); };
    assert(private!=None);
    var absent=None:Optional[Result];
    var missing=try { absent.child=Result(child=None,id=99); };
    assert(missing!=None);
    print.newline("rolled back");
    var target=Container(saved=None);
    var published=try { var discarded=produce(target); };
    assert(published!=None);
    assert(target.saved.id==80);
    assert(target.saved.child.id==82);
    var outside=Destroying(target=None,value=None,id=91);
    var invalid=try { var inside=Destroying(target=outside,value=None,id=90); };
    assert(invalid!=None);
    assert(outside.value==None);
    print.newline("published");
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in ["c", "nasm"] {
        if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
            continue;
        }
        for level in ["-O0", "-O2"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .args(["build", project.0.to_str().unwrap(), level])
                .env("ADAMANTIUM_BACKEND", backend)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Portable.exe"
            } else {
                "target/Portable"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stdout).replace('\r', ""),
                "82\n80\nrolled back\npublished\n91\ncontainer\n82\n80\n",
                "{backend} {level}"
            );
        }
    }
}

#[test]
#[ignore = "requires native linker and NASM for the assembly backend"]
fn borrowed_reference_calls_and_independent_parameter_updates_agree_across_backends() {
    let project = Project::new(
        "borrowed-reference-calls",
        r#"
fun identity(pointer:offset[int]) result:offset[int] { result=pointer; }
fun forward(pointer:offset[int]) result:offset[int] { result=identity(pointer); }
fun choose(a:offset[int],b:offset[int],flag:bool) result:offset[int] {
    if flag { result=forward(a); return result; }
    result=forward(b);
}
fun recurse(pointer:offset[int],n:int) result:offset[int] {
    if n==0 { result=pointer; return result; }
    result=recurse(pointer,n-1);
}
fun update(items:List[List[int]]) result:int {
    for i in 0..1000 { items[0]=List[i,i+1]; }
    result=items[0][0];
}
fun rebind(items:List[int]) result:int {
    items[0]=2;
    for i in 0..1000 { items=List[i]; }
    result=items[0];
}
fun main() {
    var a=1; var b=2;
    var first=choose(a.offset,b.offset,true);
    var second=choose(a.offset,b.offset,false);
    a=41; b=42;
    print.newline(first.by_offset);
    print.newline(second.by_offset);
    print.newline(recurse(first,4).by_offset);
    var items=List[List[7]];
    for i in 0..3 { print.newline(update(items)); }
    print.newline(items[0][0]);
    var original=List[8];
    print.newline(rebind(original));
    print.newline(original[0]);
    var exclusive=List[9];
    print.newline(rebind(exclusive));
}
"#,
    );
    for mode in ["ownership", "normal", "none"] {
        fs::write(
            project.0.join("Adamantium.toml"),
            format!("[profile.dev]\ngarbage-collector='{mode}'\n"),
        )
        .unwrap();
        for backend in ["c", "nasm"] {
            if backend == "nasm" && std::env::consts::ARCH != "x86_64" {
                continue;
            }
            for level in ["-O0", "-O2"] {
                let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                    .args(["build", project.0.to_str().unwrap(), level])
                    .env("ADAMANTIUM_BACKEND", backend)
                    .output()
                    .unwrap();
                assert!(
                    build.status.success(),
                    "{mode} {backend} {level}: {}",
                    String::from_utf8_lossy(&build.stderr)
                );
                let output = Command::new(project.0.join(if cfg!(windows) {
                    "target/Portable.exe"
                } else {
                    "target/Portable"
                }))
                .output()
                .unwrap();
                assert!(
                    output.status.success(),
                    "{mode} {backend} {level}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout).replace('\r', ""),
                    "41\n42\n41\n999\n999\n999\n7\n999\n8\n999\n",
                    "{mode} {backend} {level}"
                );
            }
        }
    }
}
