use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("adamantium-optimization-{}", std::process::id()));
        fs::create_dir_all(root.join("code")).unwrap();
        // This fixture exercises features beyond the current ownership subset.
        fs::write(
            root.join("Adamantium.toml"),
            "[profile.dev]\ngarbage-collector='none'\n",
        )
        .unwrap();
        fs::write(
            root.join("project.toml"),
            "name='Optimization'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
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
#[ignore = "requires native assembler and linker"]
fn optimized_executables_preserve_values_errors_aliases_and_side_effects() {
    let cases: &[(&str, &[&str])] = &[
        (
            "fun main(value:int) { print.newline(value%3); print.newline(value/3); print.newline(value%-1); var error=try { print.newline(value/-1); }; print.newline(error); var zero=try { print.newline(value/0); }; print.newline(zero); var remzero=try { print.newline(value%0); }; print.newline(remzero); }",
            &["0", "-17", "17", "2147483647", "-2147483648"],
        ),
        (
            "fun main(value:int) { var a=value+1; var b=value+1; print.newline(a); print.newline(b); print.newline((value*2)+0); print.newline(value-1); }",
            &["0", "-12", "2147483647", "-2147483648", "1073741824"],
        ),
        (
            "fun double(n:int) result:int { result=n*2; } fun main(value:int) { print.newline(double(value)); var error=try { print.newline(double(value+1)); }; print.newline(error); }",
            &["0", "-12", "1073741824", "2147483647"],
        ),
        (
            "fun main(value:float) { print.newline((value*2.0)+0.0); print.newline(value*1.0); print.newline(value/1.0); }",
            &["0.0", "-0.0", "1.25", "NaN", "inf"],
        ),
        (
            "fun main(value:int) { var saved=7; var i=0; while i<value { print.newline(saved); i=i+1; } var xs=List[1,2]; var copy=xs; copy[0]=9; print.newline(xs[0]); print.newline(copy[0]); var empty=List[]:List[int]; for x in empty { print.newline(x); } }",
            &["0", "2"],
        ),
        (
            "fun main(value:int) { var x=1; var address=x.offset; x=value; print.newline(address.by_offset); var error=try { var xs=List[1]; print.newline(xs[2]); }; print.newline(error); }",
            &["0", "9"],
        ),
        (
            "fun main(value:u64) { print.newline(value<(1:u64)); print.newline(value>=(18446744073709551615:u64)); print.newline(value==(0:u64)); }",
            &["0", "1", "9223372036854775808", "18446744073709551615"],
        ),
        (
            "fun main(value:i64) { print.newline(value<(0:i64)); print.newline(value>=(0:i64)); print.newline(value!=(0:i64)); }",
            &["0", "-1", "-9223372036854775808", "9223372036854775807"],
        ),
        (
            "fun recurse(n:int) result:int { if n==0 { result=0; return result; } result=n+recurse(n-1); } fun main(value:int) { var total=0; for i in 0..value { for j in 0..3 { if j==1 { continue; } total=total+i; } } print.newline(total); print.newline(recurse(5)); }",
            &["0", "4"],
        ),
        (
            "fun main(value:int) { var total=value; for i in 0..3 { total=total+i; print.newline(total); } for j in 5..5 { print.newline(j); } for k in 3..1 { print.newline(k); } print.newline(total); }",
            &["0", "-12", "2147483647"],
        ),
    ];
    for (source, values) in cases {
        let project = Project::new(source);
        let mut baseline = Vec::new();
        for level in ["-O0", "-O1", "-O2", "-O3", "-Os", "-Oz"] {
            let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
                .arg("build")
                .arg(&project.0)
                .arg(level)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{level}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let executable = project.0.join(if cfg!(windows) {
                "target/Optimization.exe"
            } else {
                "target/Optimization"
            });
            for (index, value) in values.iter().enumerate() {
                let output = Command::new(&executable)
                    .args(["--value", value])
                    .output()
                    .unwrap();
                let observed = (output.status.code(), output.stdout, output.stderr);
                if level == "-O0" {
                    if index == 0 {
                        assert_eq!(observed.0, Some(0), "baseline failed: {source}");
                    }
                    baseline.push(observed);
                } else {
                    assert_eq!(
                        observed, baseline[index],
                        "{level}, input {value}, source {source}"
                    );
                }
            }
        }
    }
}
