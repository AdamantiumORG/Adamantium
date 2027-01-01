use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "adamantium-characters-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("code")).unwrap();
        fs::write(
            path.join("project.toml"),
            "name='Characters'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(path.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(path.join("code/main.ad"), source).unwrap();
        Self(path)
    }
    fn run(&self, backend: &str, level: &str) -> String {
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_BACKEND", backend)
            .args(["build", self.0.to_str().unwrap(), level])
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{backend} {level}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let out = Command::new(self.0.join("target").join(if cfg!(windows) {
            "Characters.exe"
        } else {
            "Characters"
        }))
        .output()
        .unwrap();
        assert!(
            out.status.success(),
            "{backend} {level}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    }
    fn check_error(&self, expected: &str) {
        let output = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["check", self.0.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{error}");
    }
    fn run_error(&self, backend: &str, expected: &str) {
        let build = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_BACKEND", backend)
            .args(["build", self.0.to_str().unwrap(), "-O0"])
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(self.0.join("target").join(if cfg!(windows) {
            "Characters.exe"
        } else {
            "Characters"
        }))
        .output()
        .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn file_constants_are_checked_and_used_on_both_backends() {
    let project = Project::new(
        "const ANSWER: i64 = BASE + 22; const BASE: i64 = 20; const ENABLED: bool = true; fun main() { if ENABLED { print.newline(ANSWER); } let ANSWER=7; print.newline(ANSWER); let read=closure Reader[]() result:i64 { result=BASE+22; }; print.newline(read()); }",
    );
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "42\n7\n42\n");
        }
    }
    let variants = Project::new(
        "enum State { ready, stopped } const READY:State=State.ready; fun main() { match READY { State.ready => { println(42); } State.stopped => { println(0); } } }",
    );
    for backend in backends() {
        assert_eq!(variants.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn file_constants_reject_non_constant_values_and_cycles() {
    Project::new("const ANSWER:int = 1/0; fun main() { print.newline(ANSWER); }")
        .check_error("arithmetic overflow");
    Project::new("const ANSWER:int = ANSWER+1; fun main() { print.newline(ANSWER); }")
        .check_error("depends on itself");
    Project::new("const UNUSED:int = 1/0; fun main() {}").check_error("arithmetic overflow");
    Project::new("const UNUSED:bool = 42; fun main() {}").check_error("cannot assign or convert");
    Project::new("const ANSWER:String = \"hello\"; fun main() {}")
        .check_error("const does not support");
    Project::new("const value:int=1; fun value() r:int { r=2; } fun main() {}")
        .check_error("declared twice");
    Project::new("const Item:int=1; record Item(n:int) {} fun main() {}")
        .check_error("declared twice");
}

#[test]
fn public_file_constant_is_available_through_imports() {
    let project = Project::new(
        "pack values; use values:ANSWER; fun main() { print(ANSWER); println(); print.sameline(\"!\"); print.newline(); println(values:ANSWER); }",
    );
    fs::write(
        project.0.join("code/values.ad"),
        "pub const ANSWER: int = 42; const PRIVATE: int = 7;",
    )
    .unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "42\n!\n42\n");
        }
    }
    let private = Project::new("pack values; use values:PRIVATE; fun main() {}");
    fs::write(
        private.0.join("code/values.ad"),
        "pub const ANSWER: int = 42; const PRIVATE: int = 7;",
    )
    .unwrap();
    private.check_error("private in module");
}
fn backends() -> Vec<&'static str> {
    let mut result = vec!["c"];
    if cfg!(target_arch = "x86_64")
        && Command::new("nasm")
            .arg("-v")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        result.push("nasm");
    }
    result
}

#[test]
fn unicode_character_lists_have_backend_parity() {
    let project = Project::new(
        r#"
pack std/lists;
use std/lists:[length,reversed,sorted,filled];
class Box(pub text:String) {}
fun echo_char(value:char) result:char { result=value; }
fun returned() result:String { result="returned🔥"; }
fun identity<T>(value:List[T]) result:List[T] { result=value; }
fun main() {
    let a:char='A'; let b:char='è'; let c:char='🔥';
    assert(echo_char(c)=='🔥');
    let maybe:Optional[char]=c; assert(maybe==c);
    println(a); println(b); println(c);
    let text:String="Caffè";
    assert(text.length()==5); assert(text.byte_length()==6); assert(text.grapheme_length()==5);
    let count=0;
    for character in text { count+=1; println(character); }
    assert(count==5);
    let list:List[char]=List['C','a','f','f','è'];
    assert(text==list); assert(identity<char>(list)==text);
    assert("é"!="e\u{301}"); assert("e\u{301}".length()==2); assert("e\u{301}".grapheme_length()==1);
    assert("👨‍👩‍👧‍👦".grapheme_length()==1); assert("🇵🇱".grapheme_length()==1);
    assert(length<char>(text)==5);
    assert(reversed<char>(text)=="èffaC");
    assert(sorted<char>("èba🔥")=="abè🔥");
    assert(filled<char>("abc",'🔥')=="🔥🔥🔥");
    let original:String="abc"; let copy=original; copy[0]='🔥'; assert(original=="abc");
    let changed:String="abc"; let position=0;
    for character in changed { if position==0 { changed[1]='🔥'; } if position==1 { assert(character=='🔥'); } position+=1; }
    match '🔥' { 'A' => { assert(false); } '🔥' => { assert(true); } }
    let empty:String=""; assert(empty.length()==0); assert(empty.byte_length()==0);
    let joined=text+"🔥"; assert(joined.length()==6); assert(joined.byte_length()==10);
    let optional:Optional[String]=returned(); println(optional);
    let box=Box(text=returned()); println(box.text);
    let nested:List[String]=List["a", "è", "🔥"]; for item in nested { println(item); }
    let mutable:List[char]="abc"; mutable[1]='🔥'; assert(mutable=="a🔥c"); println(mutable);
    let repeated:List[String]=List["old"];
    for i in 0..1000 { repeated=List["Caffè🔥"]; }
    assert(repeated[0]=="Caffè🔥");
    println('A'.as(u32)); println(128293.as(char));
}
"#,
    );
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(
                project.run(backend, level),
                "A\nè\n🔥\nC\na\nf\nf\nè\nreturned🔥\nreturned🔥\na\nè\n🔥\na🔥c\n65\n🔥\n"
            );
        }
    }
}

#[test]
fn invalid_character_literals_are_diagnosed() {
    for literal in [
        "''",
        "'ab'",
        "'é'",
        "'\\u{d800}'",
        "'\\u{110000}'",
        "'\\u{}'",
    ] {
        let project = Project::new(&format!("fun main() {{ var value={literal}; }}"));
        let check = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["check", project.0.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(!check.status.success(), "accepted {literal}");
    }
}

#[test]
fn character_lists_reuse_hash_collections_and_random_list_operations() {
    let project = Project::new(
        r#"
pack std/collections;
use std/collections:[HashMap];
pack std/random;
fun main() {
    let words=HashMap<char,String>(); words.insert('🔥',"hot");
    assert(words.get_or('🔥',"")=="hot"); assert(words.keys()[0]=='🔥');
    let copied=words.get_or('🔥',""); copied[0]='H'; assert(words.get_or('🔥',"")=="hot");
    let letters=HashMap<String,char>(); let key:String="abc";
    letters.insert(key,'è'); key[0]='🔥';
    assert(letters.contains_key("abc")); assert(not letters.contains_key(key));
    assert(letters.values()[0]=='è');
    for i in 0..100 { let chosen=rng.choise("è🔥"); assert(chosen=='è' or chosen=='🔥'); }
    let shuffled=rng.shuffle("aè🔥"); assert(shuffled.length()==3); assert(shuffled.byte_length()==7);
    println("collections ok");
}
"#,
    );
    // Collections retain their existing explicit tracing-mode contract.
    fs::write(
        project.0.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "collections ok\n");
        }
    }
}

#[test]
fn named_records_construct_and_read_fields_on_both_backends() {
    let project = Project::new(
        "record Point(x:int,y:int) {} fun main() { let p=Point(y=20,x=22); print.newline(p.x+p.y); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn generic_records_specialize_on_both_backends() {
    let project = Project::new(
        "record Pair<T>(first:T,second:T) {} fun main() { let pair=Pair<int>(second=19,first=23); print.newline(pair.first+pair.second); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn record_equality_compares_fields_on_both_backends() {
    let project = Project::new(
        "record Point(x:int,y:int) {} fun main() { let a=Point(x=1,y=2); let b=Point(y=2,x=1); let c=Point(x=1,y=3); print.newline(a==b); print.newline(a==c); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\nfalse\n");
        assert_eq!(project.run(backend, "-O2"), "true\nfalse\n");
    }
}

#[test]
fn record_field_destructuring_runs_on_both_backends() {
    let project = Project::new(
        "record Point(x:int,y:int) {} fun main() { let Point(y=right,x=left)=Point(x=20,y=22); print.newline(left+right); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn records_hold_enums_and_compare_them_on_both_backends() {
    let project = Project::new(
        "enum State { ready, done } record Item(state:State,count:int) {} fun main() { let a=Item(state=State.ready,count=3); let b=Item(count=3,state=State.ready); let c=Item(count=3,state=State.done); print.newline(a==b); print.newline(a==c); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\nfalse\n");
    }
}

#[test]
fn record_literal_patterns_and_guards_run_on_both_backends() {
    let project = Project::new(
        "record Point(x:int,y:int) {} fun main() { let p=Point(x=2,y=3); match p { Point(x=1,y=3) => { print.newline(1); }, Point(x=2,y=3) if false => { print.newline(2); }, Point(x=2,y=3) => { print.newline(42); }, _ => { print.newline(0); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn nested_records_preserve_owned_fields_on_both_backends() {
    let project = Project::new(
        "record Inner(value:int) {} record Outer(inner:Inner,label:String) {} fun main() { let outer=Outer(inner=Inner(value=42),label=\"answer\"); print.newline(outer.inner.value); print.newline(outer.label); print.newline(outer==Outer(inner=Inner(value=42),label=\"answer\")); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\nanswer\ntrue\n");
    }
}

#[test]
fn nested_record_patterns_match_on_both_backends() {
    let project = Project::new(
        "record Inner(value:int) {} record Outer(inner:Inner) {} fun main() { let v=Outer(inner=Inner(value=42)); match v { Outer(inner=Inner(value=42)) => { print.newline(42); }, _ => { print.newline(0); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn records_implement_traits_and_satisfy_generic_bounds() {
    let project = Project::new(
        "trait Named { fun value() r:int; } record Item(n:int) implements Named { pub fun value() r:int { r=self.n; } } fun read<T:Named>(item:T) r:int { r=item.value(); } fun main() { print.newline(read<Item>(Item(n=42))); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn generic_plain_enums_specialize_on_both_backends() {
    let project = Project::new(
        "enum Choice<T> { first, second } fun main() { let value:Choice<int>=Choice<int>.second; match value { Choice<int>.first => { print.newline(0); }, Choice<int>.second => { print.newline(42); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_payload_construction_runs_on_both_backends() {
    let project = Project::new(
        "enum Choice { empty, number(value:int), pair(left:int,right:int) } fun main() { let a=Choice.number(42); let b=Choice.pair(right=2,left=40); print.newline(a.number.value); print.newline(b.pair.left+b.pair.right); print.newline(a==Choice.number(42)); print.newline(a==b); match b { Choice.empty => { print.newline(0); } Choice.number(value=n) => { print.newline(n); } Choice.pair(left=x,right=y) if x+y==42 => { print.newline(x+y); } _ => { print.newline(-1); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n42\ntrue\nfalse\n42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n42\ntrue\nfalse\n42\n");
    }
}

#[test]
fn generic_enum_payload_and_record_return_run_on_both_backends() {
    let project = Project::new(
        "record Point(x:int,y:int) {} enum OptionValue<T> { none, some(value:T) } enum PointValue { some(value:Point) } fun make() r:OptionValue<Point> { r=OptionValue<Point>.some(Point(x=20,y=22)); } fun main() { let value=make(); let generic=OptionValue<int>.some(42); print.newline(value.some.value.x+value.some.value.y); print.newline(generic.some.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n42\n");
    }
}

#[test]
fn enum_payload_owns_nested_record_and_string_across_return() {
    let project = Project::new(
        "record Item(label:String,count:int) {} enum Result { empty, item(value:Item) } fun make() r:Result { r=Result.item(Item(label=\"owned\",count=42)); } fun main() { let result=make(); print.newline(result.item.value.label); print.newline(result.item.value.count); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "owned\n42\n");
        assert_eq!(project.run(backend, "-O2"), "owned\n42\n");
    }
}

#[test]
fn enum_payload_invalid_construction_is_rejected() {
    for (source, error) in [
        (
            "enum E { value(number:int) } fun main() { let v=E.value(); }",
            "requires 1 payload values",
        ),
        (
            "enum E { value(number:int) } fun main() { let v=E.value(number=1,number=2); }",
            "requires 1 payload values",
        ),
        (
            "enum E { value(number:int) } fun main() { let v=E.value(\"wrong\"); }",
            "expected",
        ),
        (
            "enum E { value(number:int) } fun main() { let v=E.value(1); print.newline(v.value.missing); }",
            "has no payload field",
        ),
    ] {
        Project::new(source).check_error(error);
    }
}

#[test]
fn enum_payload_matches_check_exhaustiveness_and_reachability() {
    Project::new("enum E { none, some(value:int) } fun main() { let v=E.some(1); match v { E.some(value=n) => { print.newline(n); } } }")
        .check_error("non-exhaustive enum match; missing variants: none");
    Project::new("enum E { none, some(value:int) } fun main() { let v=E.some(1); match v { E.none => {} E.some(value=n) => {} E.some(value=m) => {} } }")
        .check_error("unreachable enum match branch");
}

#[test]
fn enum_payload_literal_and_wildcard_patterns_run_on_both_backends() {
    let project = Project::new(
        "enum E { none, some(value:int) } fun main() { let v=E.some(42); match v { E.none => { print.newline(0); } E.some(value=1) => { print.newline(1); } E.some(value=_) => { print.newline(42); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn positional_enum_payload_declarations_run_on_both_backends() {
    let project = Project::new(
        "enum Pair { values(int,int) } fun main() { let pair=Pair.values(20,22); match pair { Pair.values(x,y) => { print.newline(x+y); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_payload_access_checks_active_variant_on_both_backends() {
    let project = Project::new(
        "enum E { none, some(value:int) } fun main() { let v=E.none; print.newline(v.some.value); }",
    );
    for backend in backends() {
        project.run_error(backend, "enum payload requires variant");
    }
}

#[test]
fn nested_enum_payloads_survive_matching_and_returns() {
    let project = Project::new(
        "enum Inner { none, value(number:int) } enum Outer { empty, nested(inner:Inner) } fun make() r:Outer { r=Outer.nested(Inner.value(42)); } fun main() { let outer=make(); match outer { Outer.empty => { print.newline(0); } Outer.nested(inner=x) => { match x { Inner.none => { print.newline(0); } Inner.value(number=n) => { print.newline(n); } } } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_patterns_destructure_nested_records_and_enums() {
    let project = Project::new(
        "record Point(x:int,y:int) {} enum Inner { none, value(number:int) } enum Outer { empty, mixed(point:Point,inner:Inner) } fun main() { let outer=Outer.mixed(Point(x=20,y=22),Inner.value(22)); match outer { Outer.empty => { print.newline(0); } Outer.mixed(point=Point(x=a,y=22),inner=Inner.value(number=b)) => { print.newline(a+b); } _ => { print.newline(-1); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_nested_patterns_fall_through_guards_and_preserve_owned_fields() {
    let project = Project::new(
        "record Box(label:String,value:int) {} enum E { empty, item(box:Box) } fun main() { let value=E.item(Box(label=\"kept\",value=42)); match value { E.empty => { print.newline(0); } E.item(box=Box(label=_,value=n)) if n==0 => { print.newline(-1); } E.item(box=Box(label=label,value=n)) if n==42 => { print.newline(label); print.newline(n); } _ => { print.newline(-2); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n42\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n42\n");
    }
}

#[test]
fn switch_expression_returns_values_on_both_backends() {
    let project = Project::new(
        "enum E { first, second } fun main() { let a=switch E.first { E.first => 20, E.second => 0 }; let b=switch true { false => 0, true if a==20 => 22, _ => 0 }; print.newline(a+b); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn switch_expression_rejects_missing_and_unreachable_branches() {
    Project::new("fun main() { let n=switch true { true => 1 }; }")
        .check_error("non-exhaustive switch expression");
    Project::new("fun main() { let n=switch true { true => 1, true => 2, _ => 0 }; }")
        .check_error("unreachable switch branch");
    Project::new("fun main() { let n=switch true { true => 1, false => \"wrong\" }; }")
        .check_error("cannot assign or convert");
    Project::new("record Pair(a:int,b:int) {} enum E { item(value:Pair) } fun main() { let v=E.item(Pair(a=1,b=2)); let n=switch v { E.item(value=Pair(a=x,b=x)) => 1 }; }")
        .check_error("non-exhaustive switch expression");
}

#[test]
fn switch_expression_returns_owned_enum_payload() {
    let project = Project::new(
        "enum E { none, value(text:String) } fun choose(flag:bool) r:E { r=switch flag { true => E.value(\"kept\"), false => E.none }; } fun main() { let value=choose(true); print.newline(value.value.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n");
    }
}

#[test]
fn switch_expression_preserves_single_class_destructor() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun main() { let value=switch true { true => Item(value=42), false => Item(value=0) }; print.newline(value.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn switch_expression_destructures_nested_enum_and_record_patterns() {
    let project = Project::new(
        "record Pair(left:int,right:int) {} enum E { empty, pair(value:Pair) } fun main() { let item=E.pair(Pair(left=20,right=22)); let result=switch item { E.empty => 0, E.pair(value=Pair(left=a,right=b)) if a==0 => -1, E.pair(value=Pair(left=a,right=b)) => a+b }; print.newline(result); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn irrefutable_record_switch_pattern_is_exhaustive() {
    let project = Project::new(
        "record Pair(a:int,b:int) {} fun main() { let pair=Pair(a=20,b=22); let n=switch pair { Pair(a=x,b=y) => x+y }; print.newline(n); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
    Project::new("record Pair(a:int) {} fun main() { let pair=Pair(a=1); let n=switch pair { Pair(a=x) => x, Pair(a=_) => 0 }; }")
        .check_error("unreachable switch branch after record pattern");
}

#[test]
fn value_blocks_capture_outer_variables_and_scope_owned_values() {
    let project = Project::new(
        "enum E { none, value(text:String) } fun main() { let base=20; let result={ let delta=22; base+delta }; let selected=switch result { 42 => { let local=E.value(\"kept\"); local }, _ => E.none }; print.newline(result); print.newline(selected.value.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\nkept\n");
        assert_eq!(project.run(backend, "-O2"), "42\nkept\n");
    }
}

#[test]
fn value_block_updates_mutable_outer_binding() {
    let project = Project::new(
        "fun main() { var value=20; let result={ value=value+22; value }; print.newline(result); print.newline(value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n42\n");
    }
}

#[test]
fn value_block_transfers_nested_ownership_on_both_backends() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { some(item:Item) } fun main() { let value={ let local=E.some(Item(value=42)); local }; print.newline(value.some.item.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn value_block_returns_class_with_one_destructor() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun main() { let value={ let local=Item(value=42); local }; print.newline(value.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn value_block_destroys_local_owned_values_before_yielding_result() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun main() { let number={ let local=Item(value=1); 42 }; print.newline(number); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "99\n42\n");
    }
}

#[test]
fn value_block_keeps_local_bindings_lexically_scoped() {
    Project::new("fun main() { let value={ let local=42; local }; print.newline(local); }")
        .check_error("out of scope");
    Project::new("fun main() { let value={ let local=42; }; }")
        .check_error("value-producing block needs a final expression");
}

#[test]
fn value_block_return_cleans_owned_locals() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun make() r:int { let unused={ let local=Item(value=1); r=42; return r; 0 }; r=unused; } fun main() { print.newline(make()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "99\n42\n");
    }
}

#[test]
fn value_block_error_path_cleans_owned_locals() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun main() { let error=try { let unused={ let local=Item(value=1); panic(\"boom\"); 0 }; }; print.newline(error!=None); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "99\ntrue\n");
    }
}

#[test]
fn named_closure_captures_lexical_value_and_is_callable() {
    let project = Project::new(
        "fun main() { let base=20; let add=closure Adder[base:int](x:int) r:int { r=base+x; }; print.newline(add(22)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn zero_argument_closure_invocation_returns_its_result() {
    let project = Project::new(
        "fun main() { let constant=closure Constant[]() r:int { r=42; }; print.newline(constant()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn zero_field_class_construction_still_resolves() {
    let project = Project::new(
        "class Constant() { pub fun call() r:int { r=42; } } fun main() { let constant=Constant(); print.newline(constant.call()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn closure_returned_from_function_keeps_capture_alive() {
    let project = Project::new(
        "fun make(base:int) r:Adder { r=closure Adder[base:int](x:int) answer:int { answer=base+x; }; } fun main() { let add=make(20); print.newline(add(22)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn nested_closures_capture_records_and_enum_payloads() {
    let project = Project::new(
        "record Point(x:int) {} enum E { some(value:Point) } fun main() { let item=E.some(Point(x=20)); let outer=closure Outer[item:E](x:int) r:int { let inner=closure Inner[item:E](y:int) answer:int { answer=item.some.value.x+y; }; r=inner(x); }; print.newline(outer(22)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_reference_capture_observes_mutation() {
    let project = Project::new(
        "class Counter(pub n:int) {} fun main() { var counter=Counter(n=20); let read=closure Reader[&counter:Counter]() r:int { r=counter.n; }; counter.n=42; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn closure_mutates_its_owned_capture_between_calls() {
    let project = Project::new(
        "fun main() { let start=20; let next=closure Counter[start:int]() r:int { start=start+1; r=start; }; print.newline(next()); print.newline(next()); print.newline(start); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "21\n22\n20\n");
    }
}

#[test]
fn returned_closure_owns_captured_class_until_drop() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun make() r:Holder { let item=Item(value=42); r=closure Holder[&item:Item]() answer:int { answer=item.value; }; } fun main() { let holder=make(); print.newline(holder()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn closure_capture_declarations_validate_names_and_types() {
    Project::new("fun main() { let f=closure Bad[missing]() r:int { r=missing; }; }")
        .check_error("cannot infer the type of closure capture 'missing'");
    Project::new("fun main() { let n=1; let f=closure Bad[n:int,n:int]() r:int { r=n; }; }")
        .check_error("listed twice");
    Project::new("fun main() { let n=1; let f=closure Bad[n:String]() r:int { r=0; }; }")
        .check_error("cannot assign or convert");
    Project::new("fun main() { let n=1; let f=closure Bad[n:int](n:int) r:int { r=n; }; }")
        .check_error("shadows a capture");
    Project::new("fun main() { let n=1; let f=closure Bad[n:int]() r:int { let n=2; r=n; }; }")
        .check_error("shadows a capture");
}

#[test]
fn closure_infers_capture_types_from_parameters_and_annotated_locals() {
    let project = Project::new(
        "fun make(base:int) r:Adder { let delta:int=2; r=closure Adder[base,delta](value:int) answer:int { answer=base+delta+value; }; } fun main() { let add=make(20); print.newline(add(20)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_capture_types_from_simple_initializers() {
    let project = Project::new(
        "record Item(n:int) {} enum E { full(item:Item) } fun main() { let base=20; let delta=22; let item=E.full(Item(n=base)); let read=closure Reader[item,delta]() answer:int { answer=item.full.item.n+delta; }; print.newline(read()); let add=closure Add[base](x:int) result:int { result=base+x; }; print.newline(add(22)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n42\n");
    }
}

#[test]
fn inferred_class_reference_capture_keeps_owner_alive() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } fun make() r:Reader { let item=Item(value=42); r=closure Reader[&item]() answer:int { answer=item.value; }; } fun main() { let read=make(); print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
        assert_eq!(project.run(backend, "-O2"), "42\n99\n");
    }
}

#[test]
fn closure_infers_capture_type_from_function_result() {
    let project = Project::new(
        "record Item(n:int) {} fun make() r:Item { r=Item(n=42); } fun main() { let item=make(); let read=closure Reader[item]() answer:int { answer=item.n; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_function_result_infers_nested_closure_capture() {
    let project = Project::new(
        "record Item(n:int) {} fun make() r:Item { r=Item(n=42); } macro reader() { { let item=make(); closure Reader[item]() answer:int { answer=item.n; } } } fun main() { let read=reader!(); print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_capture_through_blocks_switches_and_method_chains() {
    let project = Project::new(
        "record Item(n:int) {} class Factory() { pub fun make(n:int) result:Item { result=Item(n=n); } } fun make(n:int) result:Item { result=Item(n=n); } fun main() { let nested={ let base=20; make(base+22) }; let chosen=switch true { true => nested, false => make(0) }; let chained=Factory().make(chosen.n); let read=closure Reader[chained]() result:int { result=chained.n; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn nested_closure_infers_derived_parent_capture() {
    let project = Project::new(
        "fun make(base:int) r:Outer { r=closure Outer[base]() answer:int { let derived=base+22; let inner=closure Inner[derived]() result:int { result=derived; }; answer=inner(); }; } fun main() { let outer=make(20); print.newline(outer()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_enum_payload_fields_and_boolean_expressions() {
    let project = Project::new(
        "record Data(n:int) {} enum E { some(value:Data) } fun main() { let item=E.some(Data(n=42)); let number=item.some.value.n; let ready=number==42 and true; let read=closure Reader[ready,number]() result:int { result=switch ready { true => number, false => 0 }; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_list_element_and_index_types() {
    let project = Project::new(
        "fun main() { let values=List[20,22]; let number=values[0]+values[1]; let read=closure Reader[values,number]() result:int { result=values[0]+number-20; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_generic_enum_payload_type() {
    let project = Project::new(
        "record Item(n:int) {} enum Box<T> { empty, full(value:T) } fun main() { let boxed=Box<Item>.full(Item(n=42)); let read=closure Reader[boxed]() result:int { result=boxed.full.value.n; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_chained_returned_closure_call() {
    let project = Project::new(
        "fun make(base:int) r:Reader { r=closure Reader[base:int](x:int) answer:int { answer=base+x; }; } fun main() { let number=make(20)(22); let keep=closure Keep[number]() answer:int { answer=number; }; print.newline(keep()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_inferred_offset_capture_rejects_stack_reference_escape() {
    Project::new(
        "fun main() { let value=42; let pointer=value.offset; let read=closure Reader[pointer]() result:int { result=pointer.by_offset; }; print.newline(read()); }",
    )
    .check_error("reference storage in containers or class fields requires a verified heap lifetime");
}

#[test]
fn closure_infers_try_error_value_type() {
    let project = Project::new(
        "fun main() { let failure=try { panic(\"boom\"); }; let check=closure Check[failure]() answer:bool { answer=failure!=None; }; print.newline(check()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\n");
        assert_eq!(project.run(backend, "-O2"), "true\n");
    }
}

#[test]
fn closure_infers_cast_result_type() {
    let project = Project::new(
        "fun main() { let number=42.as(u64); let read=closure Reader[number]() answer:u64 { answer=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn power_cast_and_numeric_type_spellings_run_on_both_backends() {
    let project = Project::new(
        "fun main() { var a=10:u64; var b:u64=10; var c=10_u64; let d=42 as u64; print.newline(a+b+c+d); print.newline(2^3^2); print.newline(2**3**2); print.newline(2+3**2); print.newline(-2^2); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "72\n512\n512\n11\n-4\n");
        assert_eq!(project.run(backend, "-O2"), "72\n512\n512\n11\n-4\n");
    }
}

#[test]
fn numeric_suffixes_cover_primitive_types_and_aliases() {
    let project = Project::new(
        "define Count=i64; fun main() { print.newline(10_i8); print.newline(10_i16); print.newline(10_i32); print.newline(10_i64); print.newline(10_u8); print.newline(10_u16); print.newline(10_u32); print.newline(10_u64); print.newline(10_f32); print.newline(10_f64); print.newline(10_f128); print.newline(1.5_f32); print.newline(1e3_f64); var total:Count=1_000_Count; print.newline(total); }",
    );
    for backend in backends() {
        let expected = "10\n".repeat(11) + "1.5\n1000\n1000\n";
        assert_eq!(project.run(backend, "-O0"), expected);
        assert_eq!(project.run(backend, "-O2"), expected);
    }
}

#[test]
fn closure_infers_new_cast_and_suffix_types() {
    let project = Project::new(
        "fun main() { let left=42_u64; let right=left as u64; let read=closure Reader[left,right]() result:u64 { result=left+right-42_u64; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_power_expression_type() {
    let project = Project::new(
        "fun main() { let power=2_u64**5_u64; let read=closure Reader[power]() result:u64 { result=power+10_u64; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_switch_pattern_binding_result() {
    let project = Project::new(
        "enum E { none, some(value:int) } fun main() { let item=E.some(42); let number=switch item { E.some(value=x) => x, E.none => 0 }; let read=closure Reader[number]() result:int { result=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_nested_switch_pattern_binding_results() {
    let project = Project::new(
        "record Data(n:int) {} enum E { one(value:Data), two(value:Data) } fun main() { let item=E.one(Data(n=42)); let number=switch item { E.one(value=Data(n=x)) => x, E.two(value=Data(n=y)) => y }; let read=closure Reader[number]() result:int { result=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_switch_with_value_block_subject() {
    let project = Project::new(
        "enum E { none, some(value:int) } fun main() { let number=switch { let item=E.some(42); item } { E.some(value=x) => x, E.none => 0 }; let read=closure Reader[number]() result:int { result=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_generic_enum_switch_binding_result() {
    let project = Project::new(
        "record Data(n:int) {} enum Box<T> { none, full(value:T) } fun main() { let item=Box<Data>.full(Data(n=42)); let number=switch item { Box<Data>.full(value=Data(n=x)) => x, Box<Data>.none => 0 }; let read=closure Reader[number]() result:int { result=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_enum_extension_method_result() {
    let project = Project::new(
        "enum E { some(number:int) } extension E { pub fun value() result:int { result=self.some.number; } } fun main() { let number=E.some(42).value(); let read=closure Reader[number]() result:int { result=number; }; print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_infers_implicit_self_capture_type() {
    let project = Project::new(
        "class Counter(pub n:int) { pub fun read() result:int { let reader=closure Reader[&self]() value:int { value=self.n; }; result=reader(); } } fun main() { let counter=Counter(n=42); print.newline(counter.read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn closure_returned_from_method_keeps_self_alive() {
    let project = Project::new(
        "class Counter(pub n:int) { fun __remove__() { print.newline(99); } pub fun reader() result:Reader { result=closure Reader[&self]() value:int { value=self.n; }; } } fun make() result:Reader { let counter=Counter(n=42); result=counter.reader(); } fun main() { let read=make(); print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
        assert_eq!(project.run(backend, "-O2"), "42\n99\n");
    }
}

#[test]
fn power_rejects_negative_exponents_and_overflow() {
    for backend in backends() {
        Project::new("fun main() { print.newline(2^-1); }")
            .run_error(backend, "arithmetic overflow");
        Project::new("fun main() { print.newline(2_i64^63_i64); }")
            .run_error(backend, "outside the range of i64");
    }
    Project::new("fun main() { print.newline(2.0^2.0); }")
        .check_error("power requires integer operands");
    Project::new("fun main() { print.newline(10_bogus); }").check_error("unsupported type 'bogus'");
}

#[test]
fn returned_closure_owns_direct_record_capture() {
    let project = Project::new(
        "record Data(text:String) {} fun make() r:Reader { let data=Data(text=\"kept\"); r=closure Reader[data:Data]() text:String { text=data.text; }; } fun main() { let read=make(); print.newline(read()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n");
    }
}

#[test]
fn class_fields_hold_immutable_records() {
    let project = Project::new(
        "record Data(text:String) {} class Holder(pub data:Data) {} fun main() { let holder=Holder(data=Data(text=\"kept\")); print.newline(holder.data.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n");
    }
    Project::new("class Mutable(pub n:int) {} class Holder(pub value:Mutable) {} fun main() {}")
        .check_error("class-typed fields are not supported yet");
}

#[test]
fn transferred_class_record_fields_keep_owned_strings_alive() {
    let project = Project::new(
        "record Data(text:String) {} class Holder(pub data:Data) { fun __remove__() { print.newline(self.data.text); } } fun main() { let original=Holder(data=Data(text=\"kept\")); let copy=original; print.newline(copy.data.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\nkept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\nkept\n");
    }
}

#[test]
fn returned_closure_integrates_with_switch_and_value_block() {
    let project = Project::new(
        "fun make(base:int) r:Mapper { r=closure Mapper[base:int](x:int) result:int { result=switch x { 22 => { let value=base+x; value }, _ => 0 }; }; } fun main() { let mapper=make(20); print.newline(mapper(22)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn returned_closure_keeps_string_capture_alive() {
    let project = Project::new(
        "fun make(text:String) r:Reader { r=closure Reader[text:String]() value:String { value=text; }; } fun main() { let reader=make(\"kept\"); print.newline(reader()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n");
    }
}

#[test]
fn macros_expand_arguments_into_enum_construction_and_switches() {
    let project = Project::new(
        "macro twice($value) { $value+$value } macro wrap($value) { E.some($value) } enum E { none, some(n:int) } fun main() { let n=twice!(21); let item=wrap!(n); let answer=switch item { E.none => 0, E.some(n=x) => x }; print.newline(answer); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macros_hygienically_rename_introduced_local_bindings() {
    let project = Project::new(
        "macro increment($value) { { let temp=$value; temp+1 } } fun main() { let temp=40; let one=increment!(1); let two=increment!(temp); print.newline(one+two); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "43\n");
    }
}

#[test]
fn macro_local_hygiene_respects_nested_scope_boundaries() {
    let project = Project::new(
        "macro sum($value,$outside) { { let temp=$value; temp }+$outside } fun main() { let temp=40; print.newline(sum!(2,temp)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_definition_does_not_capture_call_site_variables() {
    Project::new("macro bad() { hidden } fun main() { let hidden=42; print.newline(bad!()); }")
        .check_error("does not resolve at its definition site");
    Project::new(
        "macro bad() { hidden=42; } fun main() { var hidden=0; bad!() print.newline(hidden); }",
    )
    .check_error("does not resolve at its definition site");
    let project = Project::new(
        "macro good($value) { $value } fun main() { let hidden=42; print.newline(good!(hidden)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_pattern_binding_shadows_call_site_name_hygienically() {
    let project = Project::new(
        "enum E { none, some(value:int) } macro read($item) { switch $item { E.some(value=x) => x, _ => 0 } } fun main() { let x=0; let item=E.some(42); print.newline(read!(item)); print.newline(x); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n0\n");
        assert_eq!(project.run(backend, "-O2"), "42\n0\n");
    }
}

#[test]
fn nested_macro_expansions_keep_distinct_local_bindings() {
    let project = Project::new(
        "macro inner($value) { { let temp=$value; temp } } macro outer($value) { inner!($value)+inner!($value) } fun main() { let temp=21; print.newline(outer!(temp)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_generated_function_parameters_keep_lexical_binding() {
    let project = Project::new(
        "class Callable() { pub fun call() r:int { r=42; } } macro item() { fun apply(f:Callable) r:int { r=f(); } } item!() fun main() { print.newline(apply(Callable())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_generated_closure_parameters_keep_lexical_binding() {
    let project = Project::new(
        "class Callable() { pub fun call() r:int { r=42; } } macro make() { closure Reader[](f:Callable) r:int { r=f(); } } fun main() { let reader=make!(); print.newline(reader(Callable())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_local_hygiene_preserves_named_payload_fields() {
    let project = Project::new(
        "enum E { some(value:int) } macro make($input) { { let value=$input; E.some(value=value) } } fun main() { let value=1; let item=make!(42); print.newline(item.some.value); print.newline(value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n1\n");
        assert_eq!(project.run(backend, "-O2"), "42\n1\n");
    }
}

#[test]
fn macro_free_function_names_resolve_at_definition_site() {
    let project = Project::new(
        "fun helper() r:int { r=42; } fun announce() r:None { print.newline(7); } macro answer() { helper() } macro show() { announce(); } fun main() { let helper=0; let announce=0; show!() print.newline(answer!()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "7\n42\n");
        assert_eq!(project.run(backend, "-O2"), "7\n42\n");
    }
}

#[test]
fn macro_calls_imported_function_after_expansion() {
    let project = Project::new(
        "pack utils; use utils:length; macro measure($value) { length($value) } fun main() { print.newline(measure!(\"Café\")); }",
    );
    fs::write(
        project.0.join("code/utils.ad"),
        "pub fun length(value:String) r:int { r=value.length(); }",
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "4\n");
        assert_eq!(project.run(backend, "-O2"), "4\n");
    }
}

#[test]
fn macro_definition_binding_keeps_lowercase_type_constructors() {
    let project = Project::new(
        "record point(x:int) {} macro make() { point(x=42) } fun main() { let item=make!(); print.newline(item.x); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_local_name_does_not_rename_type_constructor() {
    let project = Project::new(
        "record point(x:int) {} macro make() { { let point=1; point(x=42) } } fun main() { let item=make!(); print.newline(item.x); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_local_name_does_not_rename_nested_type_annotation() {
    let project = Project::new(
        "record point(x:int) {} macro make() { { let point=1; let items:List[point]=List[point(x=42)]; items[0] } } fun main() { let item=make!(); print.newline(item.x); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_imported_type_constructor_ignores_local_name() {
    let project = Project::new(
        "pack utils; use utils:point; macro make() { { let point=1; point(x=42) } } fun main() { let item=make!(); print.newline(item.x); }",
    );
    fs::write(
        project.0.join("code/utils.ad"),
        "pub record point(x:int) {}",
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_local_call_does_not_resolve_to_imported_function() {
    let project = Project::new(
        "pack utils; use utils:work; macro call_local() { { let work=closure Worker[]() result:int { result=42; }; work() } } fun main() { print.newline(call_local!()); }",
    );
    fs::write(
        project.0.join("code/utils.ad"),
        "pub fun work() result:int { result=7; }",
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_cast_uses_type_name_despite_local_collision() {
    let project = Project::new(
        "record point(x:int) {} macro make() { { let point=1; point(x=42) as point } } fun main() { let item=make!(); print.newline(item.x); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_local_after_cast_keeps_its_value_binding() {
    let project = Project::new(
        "record point(x:int) {} macro answer() { { let point=1; (41 as int)+point } } fun main() { print.newline(answer!()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn infix_cast_resolves_imported_record_type() {
    let project = Project::new(
        "pack utils; use utils:Count; fun main() { let n=Count(x=42) as Count; print.newline(n.x); }",
    );
    fs::write(
        project.0.join("code/utils.ad"),
        "pub record Count(x:int) {}",
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macros_expand_before_closure_lowering_and_forward_definitions() {
    let project = Project::new(
        "fun main() { let base=20; let add=capture!(base); print.newline(add(22)); } macro capture($name) { closure Adder[$name:int](x:int) r:int { r=$name+x; } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn repeated_macro_closures_receive_distinct_generated_types() {
    let project = Project::new(
        "record Reader(n:int) {} macro make($value) { { let reader:Reader=closure Reader[$value:int]() result:int { result=$value; }; reader } } fun main() { let base=20; let other=22; let first=make!(base); let second=make!(other); print.newline(first()+second()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macro_closure_names_are_distinct_across_nested_scopes() {
    let project = Project::new(
        "macro sum($left,$right) { { let first={ closure Reader[$left:int]() result:int { result=$left; } }; let second={ closure Reader[$right:int]() result:int { result=$right; } }; first()+second() } } fun main() { let left=20; let right=22; print.newline(sum!(left,right)); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn macros_expand_item_and_statement_forms() {
    let project = Project::new(
        "macro item() { record Point(x:int) {} } macro show($value) { print.newline($value); } item!() fun main() { let point=Point(x=42); show!(point.x) }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn macro_argument_and_definition_errors_are_diagnostic() {
    Project::new("fun main() { let n=missing!(1); }").check_error("macro 'missing' is not defined");
    Project::new("macro one($value) { $value } fun main() { let n=one!(); }")
        .check_error("expects 1 arguments, found 0");
    Project::new("macro bad($x,$x) { $x } fun main() {}").check_error("listed twice");
    Project::new("macro again() { again!() } fun main() { again!() }")
        .check_error("macro expansion exceeds 256 invocations");
}

#[test]
fn nested_switch_expressions_infer_branch_result_types() {
    let project = Project::new(
        "fun main() { let number=switch true { true => switch false { true => 0, false => { let value=42; value } }, false => 0 }; print.newline(number); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn record_patterns_bind_fields_and_apply_guards() {
    let project = Project::new(
        "record Point(x:int,y:int) {} fun main() { let point=Point(x=20,y=22); match point { Point(x=a,y=b) if a+b==42 => { print.newline(a+b); } _ => { print.newline(0); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn repeated_record_pattern_bindings_compare_fields() {
    let project = Project::new(
        "record Pair(x:int,y:int) {} fun main() { let equal=Pair(x=21,y=21); let different=Pair(x=20,y=22); match equal { Pair(x=n,y=n) => { print.newline(n+n); } _ => { print.newline(0); } } match different { Pair(x=n,y=n) => { print.newline(0); } _ => { print.newline(42); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n42\n");
    }
}

#[test]
fn irrefutable_record_patterns_are_exhaustive() {
    let project = Project::new(
        "record Pair(x:int,y:int) {} fun main() { let pair=Pair(x=20,y=22); match pair { Pair(x=a,y=b) => { print.newline(a+b); } } }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
    Project::new("record Pair(x:int,y:int) {} fun main() { let pair=Pair(x=1,y=2); match pair { Pair(x=a,y=b) => {} _ => {} } }")
        .check_error("unreachable '_' match branch");
}

#[test]
fn enum_payloads_compare_in_tracing_runtime() {
    let project = Project::new(
        "enum Value { number(n:int) } fun main() { print.newline(Value.number(42)==Value.number(42)); }",
    );
    fs::write(
        project.0.join("Adamantium.toml"),
        "[profile.dev]\ngarbage-collector='normal'\n",
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\n");
    }
}

#[test]
fn enum_payload_moves_out_of_inner_scope() {
    let project = Project::new(
        "record Item(text:String) {} enum E { none, some(value:Item) } fun main() { var saved=E.none; if true { let local=E.some(Item(text=\"kept\")); saved=local; } print.newline(saved.some.value.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "kept\n");
        assert_eq!(project.run(backend, "-O2"), "kept\n");
    }
}

#[test]
fn enum_payload_runs_nested_class_destructor_once() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { empty, some(item:Item) } fun main() { let value=E.some(Item(value=42)); print.newline(value.some.item.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn copying_enum_payload_keeps_single_nested_destructor() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { some(item:Item) } fun main() { let first=E.some(Item(value=42)); let second=first; print.newline(second.some.item.value); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n");
    }
}

#[test]
fn failed_enum_payload_initialization_cleans_initialized_fields() {
    let project = Project::new(
        "class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { some(item:Item,number:int) } fun fail() r:int { panic(\"boom\"); r=0; } fun main() { let error=try { let value=E.some(Item(value=42),fail()); }; print.newline(error!=None); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "99\ntrue\n");
    }
}

#[test]
fn enum_payloads_satisfy_comparable_generic_constraint() {
    let project = Project::new(
        "enum E { value(number:int) } fun same<T:comparable>(left:T,right:T) r:bool { r=left==right; } fun main() { print.newline(same<E>(E.value(42),E.value(42))); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\n");
    }
}

#[test]
fn optional_associated_value_enum_preserves_discriminant() {
    let project = Project::new(
        "enum E { none, value(number:int) } fun main() { let maybe:Optional[E]=E.value(42); print.newline(maybe!=None); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "true\n");
    }
}

#[test]
fn associated_value_enums_implement_traits() {
    let project = Project::new(
        "trait Named { fun value() r:int; } enum E implements Named { some(number:int) } extension E { pub fun value() r:int { r=self.some.number; } } fun read<T:Named>(item:T) r:int { r=item.value(); } fun main() { print.newline(read<E>(E.some(42))); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_traits_inherit_default_methods() {
    let project = Project::new(
        "trait Answer { fun value() r:int { r=42; } } enum E implements Answer { some(number:int) } fun main() { print.newline(E.some(1).value()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn enum_trait_requirements_are_checked() {
    Project::new(
        "trait T { fun value() r:int; } enum E implements T { some(n:int) } fun main() {}",
    )
    .check_error("missing method 'value'");
    Project::new("trait T { fun value() r:int; } enum E implements T { some(n:int) } extension E { pub fun value() r:bool { r=true; } } fun main() {}")
        .check_error("does not match the required signature");
}

#[test]
fn specialized_enums_keep_trait_implementations() {
    let project = Project::new(
        "trait Answer { fun value() r:int { r=42; } } enum E<T> implements Answer { some(item:T) } fun main() { print.newline(E<int>.some(1).value()); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn lists_of_associated_value_enums_preserve_nested_strings() {
    let project = Project::new(
        "enum E { value(text:String) } fun main() { let values:List[E]=List[E.value(\"first\"),E.value(\"second\")]; print.newline(values[1].value.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "second\n");
    }
}
