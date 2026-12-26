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
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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
    print(a); print(b); print(c);
    let text:String="Caffè";
    assert(text.length()==5); assert(text.byte_length()==6); assert(text.grapheme_length()==5);
    let count=0;
    for character in text { count+=1; print(character); }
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
    let optional:Optional[String]=returned(); print(optional);
    let box=Box(text=returned()); print(box.text);
    let nested:List[String]=List["a", "è", "🔥"]; for item in nested { print(item); }
    let mutable:List[char]="abc"; mutable[1]='🔥'; assert(mutable=="a🔥c"); print(mutable);
    let repeated:List[String]=List["old"];
    for i in 0..1000 { repeated=List["Caffè🔥"]; }
    assert(repeated[0]=="Caffè🔥");
    print('A'.as(u32)); print(128293.as(char));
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
    print("collections ok");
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
