use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str, source: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("adamantium-portable-{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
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
