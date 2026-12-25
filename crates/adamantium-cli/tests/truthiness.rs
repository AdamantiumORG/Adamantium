use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("adamantium-truthiness-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Truthiness'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(root.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(
            root.join("code/main.ad"),
            r#"
fun absent() result:Optional[int] { result=None; }
fun boolean() result:Optional[bool] { print.newline("called"); result=false; }
class Empty() { fun __new__() {} }
fun main() {
    if 0 { print.newline("zero"); }
    if 0.0 { print.newline("float"); }
    if "" { print.newline("string"); }
    var empty=List[]:List[int];
    if empty { print.newline("list"); }
    var object=Empty();
    if object { print.newline("object"); }
    if false { print.newline("wrong"); }
    if None { print.newline("wrong"); }
    if absent() { print.newline("wrong"); } else { print.newline("absent"); }
    var optional=false:Optional[bool];
    if optional { print.newline("wrong"); }
    if optional <- { print.newline("present false"); }
    optional=None;
    if optional <- { print.newline("wrong"); } else { print.newline("missing"); }
    var zero=0:Optional[int];
    if zero { print.newline("optional zero"); }
    var text="":Optional[string];
    if text { print.newline("optional string"); }
    text=None;
    if text { print.newline("wrong"); }
    var nested=optional:Optional[Optional[bool]];
    if nested { print.newline("wrong"); }
    if nested <- { print.newline("nested present"); }
    nested=None;
    if nested { print.newline("wrong"); }
    var error=try { if List[1][2] { print.newline("wrong"); } };
    if error { print.newline("caught"); }
    if boolean() { print.newline("wrong"); }
    if boolean() <- { print.newline("returned false"); }
    if false <- { print.newline("plain false present"); }
    if None <- { print.newline("wrong"); }
    var i=0;
    while i { print.newline("loop zero"); i=1; break; }
    until None { print.newline("until"); break; }
    if i < -1 { print.newline("wrong"); }
}
"#,
        )
        .unwrap();
        Self(root)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn conditions_distinguish_false_absence_and_valid_empty_values() {
    let project = Project::new();
    let expected = "zero\nfloat\nstring\nlist\nobject\nabsent\npresent false\nmissing\noptional zero\noptional string\nnested present\ncaught\ncalled\ncalled\nreturned false\nplain false present\nloop zero\nuntil\n";
    for backend in ["nasm", "c"] {
        if backend == "nasm" && !cfg!(target_arch = "x86_64") {
            continue;
        }
        fs::write(
            project.0.join("Adamantium.toml"),
            format!("[build]\nbackend='{backend}'\n[profile.dev]\ngarbage-collector='none'\n"),
        )
        .unwrap();
        for level in ["-O0", "-O1", "-O2", "-O3", "-Os", "-Oz"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{backend} {level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(project.0.join(if cfg!(windows) {
                "target/Truthiness.exe"
            } else {
                "target/Truthiness"
            }))
            .output()
            .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .replace("\r\n", "\n"),
                expected,
                "{backend} {level}"
            );
        }
    }
    for triple in [
        "aarch64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-apple-darwin",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .arg("build")
            .arg(&project.0)
            .args(["--target", triple, "--emit", "object"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{triple}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn presence_suffix_formatting_is_stable_and_parseable() {
    let source = "fun main() { var value=false:Optional[bool]; if value <- { print.newline(value); } if value!=None { print.newline(value); } }";
    let formatted = adamantium_fmt::format_source(source).unwrap();
    assert_eq!(
        adamantium_fmt::format_source(&formatted).unwrap(),
        formatted
    );
    adamantium_cli::check_frontend_input(&formatted, false).unwrap();
}
