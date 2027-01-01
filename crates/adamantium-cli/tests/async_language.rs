//! These tests compile and run Adamantium programs, not just syntax fixtures.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "adamantium-async-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("code")).unwrap();
        // This fixture exercises features beyond the current ownership subset.
        fs::write(
            path.join("Adamantium.toml"),
            "[profile.dev]\ngarbage-collector='none'\n",
        )
        .unwrap();
        fs::write(
            path.join("project.toml"),
            "name='AsyncTest'\nversion='1.0.0'\ndescription=''\nauthors=[]\n",
        )
        .unwrap();
        fs::write(path.join("requirement.toml"), "[packages]\n").unwrap();
        fs::write(path.join("code/main.ad"), source).unwrap();
        Self(path)
    }
    fn run(&self, backend: &str, level: &str) -> String {
        let built = Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .env("ADAMANTIUM_BACKEND", backend)
            .args(["build", self.0.to_str().unwrap(), level])
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let executable = self.0.join("target").join(if cfg!(windows) {
            "AsyncTest.exe"
        } else {
            "AsyncTest"
        });
        let mut child = Command::new(executable)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let output = child.wait_with_output().unwrap();
                panic!(
                    "async executable deadlocked: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            thread::sleep(Duration::from_millis(5));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{backend} {level}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    }
    fn check(&self) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_adamantium"))
            .args(["check", self.0.to_str().unwrap()])
            .output()
            .unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn backends() -> Vec<&'static str> {
    let mut backends = vec!["c"];
    if cfg!(target_arch = "x86_64")
        && Command::new("nasm")
            .arg("-v")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        backends.push("nasm");
    }
    backends
}

#[test]
fn async_workers_return_associated_value_enums() {
    let project = Project::new(
        "use std/[async,asyncfun]; enum Answer { none, value(number:int,text:String) } #[asyncfun] fun worker() r:Answer { r=Answer.value(number=42,text=\"worker\"); } fun main() { let answer=async.await(worker()); print.newline(answer.value.number); print.newline(answer.value.text); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\nworker\n");
    }
}

#[test]
fn async_worker_runs_power_and_numeric_suffixes() {
    let project = Project::new(
        "use std/[async,asyncfun]; #[asyncfun] fun worker() r:u64 { let base=2_u64; r=base**5_u64; } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "32\n");
        assert_eq!(project.run(backend, "-O2"), "32\n");
    }
}

#[test]
fn async_workers_evaluate_switch_expressions() {
    let project = Project::new(
        "use std/[async,asyncfun]; #[asyncfun] fun worker() r:int { r=switch true { false => 0, true => 42 }; } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn async_workers_switch_on_enum_payload_patterns() {
    let project = Project::new(
        "use std/[async,asyncfun]; record Pair(a:int,b:int) {} enum E { none, pair(value:Pair) } #[asyncfun] fun worker() r:int { let value=E.pair(Pair(a=20,b=22)); r=switch value { E.none => 0, E.pair(value=Pair(a=x,b=y)) => x+y }; } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn async_workers_evaluate_value_blocks_with_captures() {
    let project = Project::new(
        "use std/[async,asyncfun]; #[asyncfun] fun worker(base:int) r:int { r={ let delta=22; switch base { 20 => base+delta, _ => 0 } }; } fun main() { print.newline(async.await(worker(20))); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn async_value_block_returns_owned_enum_payload() {
    let project = Project::new(
        "use std/[async,asyncfun]; class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { some(item:Item) } #[asyncfun] fun worker() r:E { r={ let local=E.some(Item(value=42)); local }; } fun main() { let value=async.await(worker()); print.newline(value.some.item.value); }",
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n99\n");
    }
}

#[test]
fn generic_enum_record_switch_and_value_block_integrate_with_async() {
    let project = Project::new(
        "use std/[async,asyncfun]; record Item(n:int) {} enum Box<T> { empty, full(value:T) } #[asyncfun] fun worker() r:Box<Item> { r={ let item=Item(n=42); Box<Item>.full(item) }; } fun main() { let item=async.await(worker()); let number=switch item { Box<Item>.empty => 0, Box<Item>.full(value=Item(n=x)) => { let answer=x; answer } }; print.newline(number); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn async_worker_calls_closure_with_captured_enum_payload() {
    let project = Project::new(
        "use std/[async,asyncfun]; enum E { some(n:int) } #[asyncfun] fun worker() r:int { let value=E.some(20); let add=closure Adder[value:E](x:int) answer:int { answer=value.some.n+x; }; r=add(22); } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn async_worker_runs_macro_expansion_through_native_backends() {
    let project = Project::new(
        "use std/[async,asyncfun]; macro twice($value) { $value+$value } #[asyncfun] fun worker() r:int { r=twice!(21); } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}

#[test]
fn macro_closure_generic_enum_pattern_block_and_async_integrate() {
    let project = Project::new(
        "use std/[async,asyncfun]; record Item(n:int) {} enum Box<T> { empty, full(value:T) } fun adjust(value:int) r:int { r=value; } macro tweak($value) { adjust($value) } macro reader($captured) { closure Reader[$captured:Box<Item>]() answer:int { answer=switch $captured { Box<Item>.empty => 0, Box<Item>.full(value=Item(n=x)) => { let result=tweak!(x); result } }; } } #[asyncfun] fun worker() r:int { let adjust=0; let payload=Box<Item>.full(Item(n=42)); let read=reader!(payload); r=read(); } fun main() { print.newline(async.await(worker())); }",
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
        assert_eq!(project.run(backend, "-O2"), "42\n");
    }
}

#[test]
fn async_enum_payloads_transfer_nested_class_ownership() {
    let project = Project::new(
        "use std/[async,asyncfun]; class Item(pub value:int) { fun __remove__() { print.newline(99); } } enum E { some(item:Item) } #[asyncfun] fun worker() r:E { r=E.some(Item(value=42)); } fun main() { let value=async.await(worker()); print.newline(value.some.item.value); }",
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n99\n99\n");
    }
}

#[test]
fn async_ranges_include_maxima_and_preserve_nested_control_flow() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
#[asyncfun]
fun ranges() result:int {
    var total=0;
    for i in 0..=2 {
        for j in 0..=2 {
            if j==1 { continue; }
            if i==2 { break; }
            total=total+i+j;
        }
    }
    for i in (255:u8)..=(255:u8) { total=total+1; continue; }
    for i in 2..=1 { total=total+100; }
    result=total;
}
#[asyncfun]
fun exclusive_alias() result:int {
    var total=0;
    for i in 0..3 {
        var base=0;
        var alias=base.as_variable;
        alias.reattach(i);
        alias=2;
        total=total+1;
    }
    result=total;
}
fun main() {
    print.newline(async.await(exclusive_alias()));
    print.newline(async.await(ranges()));
}
"#,
    );
    for backend in backends() {
        for level in ["-O0", "-O2", "-O3"] {
            assert_eq!(project.run(backend, level), "3\n7\n");
        }
    }
}

#[test]
fn tasks_are_dormant_return_values_and_suspend_on_both_backends() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
#[asyncfun]
fun twice(value:i32) result:i32 { async.sleep(1); result=value*2; }
#[asyncfun]
fun nested() result:i32 { result=async.await(twice(21)); }
#[asyncfun]
fun zero() result:i32 { result=7; }
fun main() {
    async.configure(2);
    var task=nested();
    print.newline(async.state(task));
    async.spawn(task);
    print.newline(async.await(task));
    print.newline(async.await(task));
    print.newline(async.is_finished(task));
    print.newline(async.state(task));
    print.newline(async.await(async.spawn(zero)));
    var tasks=List[twice(1),twice(2),twice(3)];
    print.newline(async.join(async.spawn_many(tasks)));
    print.newline(async.current_worker());
}
"#,
    );
    for backend in backends() {
        for level in ["-O0", "-O2", "-O3"] {
            assert_eq!(
                project.run(backend, level),
                "Created\n42\n42\ntrue\nCompleted\n7\n[2, 4, 6]\n0\n"
            );
        }
    }
}

#[test]
fn actors_preserve_order_and_private_state_across_many_producers() {
    let project = Project::new(
        r#"
use std/[async, asyncfun, asyncclass, asynclistener];
#[asyncclass]
class Counter(counter:i32) {
    fun __new__() {}
    #[asynclistener]
    fun add(value:i32) result:None { self.counter=self.counter+value; }
    #[asynclistener]
    fun read() result:i32 { result=self.counter; }
}
fun main() {
    async.configure(3);
    var first=async.spawn_class(Counter(counter=0));
    var second=async.spawn_class(Counter(counter=100));
    for index in 0..1000 { first.add(1); second.add(2); }
    print.newline(async.await(first.read()));
    print.newline(async.await(second.read()));
    async.shutdown(first);
    async.shutdown(second);
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "1000\n2100\n");
    }
}

#[test]
fn bounded_channels_and_string_channels_suspend_and_close() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
#[asyncfun]
fun produce(queue:Channel[i32]) result:None {
    for index in 0..1000 { async.send(queue,index); }
    async.close(queue);
}
#[asyncfun]
fun consume(queue:Channel[i32]) result:i32 {
    result=0;
    var message=async.receive(queue);
    while message!=None {
        result=result+async.unwrap(message);
        message=async.receive(queue);
    }
}
fun main() {
    async.configure(1);
    var queue=async.channel(7);
    var writer=async.spawn(produce(queue));
    var reader=async.spawn(consume(queue));
    print.newline(async.await(reader));
    async.await(writer);
    var words=async.channel(1):Channel[string];
    async.send(words,"owned message");
    print.newline(async.receive(words));
    async.close(words);
    print.newline(async.receive(words));
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "499500\nowned message\nNone\n");
    }
}

#[test]
fn cancellation_failures_and_actor_failure_isolation_are_real() {
    let project = Project::new(
        r#"
use std/[async, asyncfun, asyncclass, asynclistener];
#[asyncfun]
fun forever() result:None { loop {} }
#[asyncfun]
fun fail() result:i32 { result=0; panic("task failed"); }
#[asyncclass]
class Worker() {
    fun __new__() {}
    #[asynclistener]
    fun bad() result:None { panic("listener failed"); }
    #[asynclistener]
    fun good() result:i32 { result=42; }
}
fun main() {
    async.configure(2);
    var running=async.spawn(forever());
    async.cancel(running);
    var cancelled=try { async.await(running); };
    print.newline(cancelled!=None);
    print.newline(async.state(running));
    var failed=fail();
    var error=try { async.await(failed); };
    print.newline(error!=None);
    print.newline(async.state(failed));
    print.newline(async.error(failed)!=None);
    var broken=async.spawn_class(Worker());
    var healthy=async.spawn_class(Worker());
    var failure=try { async.await(broken.bad()); };
    print.newline(failure!=None);
    print.newline(async.await(healthy.good()));
    async.shutdown(healthy);
}
"#,
    );
    for backend in backends() {
        assert_eq!(
            project.run(backend, "-O2"),
            "true\nCancelled\ntrue\nFailed\ntrue\ntrue\n42\n"
        );
    }
}

#[test]
fn mutable_messages_and_task_arguments_are_independent_snapshots() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
#[asyncfun]
fun change(items:List[i32]) result:List[i32] { items[0]=99; result=items; }
fun main() {
    async.configure(2);
    var original=List[1,2,3];
    var task=change(original);
    original[0]=7;
    print.newline(async.await(task));
    print.newline(original);
    var queue=async.channel():Channel[List[i32]];
    async.send(queue,original);
    original[0]=8;
    print.newline(async.receive(queue));
    async.close(queue);
}
"#,
    );
    for backend in backends() {
        assert_eq!(
            project.run(backend, "-O2"),
            "[99, 2, 3]\n[7, 2, 3]\n[7, 2, 3]\n"
        );
    }
}

#[test]
fn unsafe_operations_and_invalid_async_attributes_are_rejected() {
    for (source, message) in [
        (
            "use std/[async]; fun main() {var queue=async.channel();var value=1;async.send(queue,value.offset);}",
            "EASYNC001",
        ),
        (
            "use std/[async,asyncclass,asynclistener]; #[asyncclass] class Counter(pub value:i32) {fun __new__() {}} fun main(){var worker=async.spawn_class(Counter(value=0));print.newline(worker.value);}",
            "EASYNC001",
        ),
        (
            "use std/[async,asyncclass]; #[asyncclass] class Counter(pub value:i32) {fun __new__() {}} fun main(){var worker=async.spawn_class(Counter(value=0));worker.value=1;}",
            "EASYNC001",
        ),
        (
            "#[asyncfun] fun bad(pointer:offset[i32]) result:None {} fun main() { var value=1; bad(value.offset); }",
            "offset",
        ),
        (
            "#[asyncfun] fun work() result:None { var value=1; var pointer=value.offset; } fun main() {}",
            "EASYNC001",
        ),
        (
            "fun read() result:string { result=input(); } #[asyncfun] fun work() result:string { result=read(); } fun main() {}",
            "EASYNC002",
        ),
        (
            "#[asynclistener] fun invalid() {} fun main() {}",
            "asynclistener",
        ),
        (
            "#[asyncclass] fun invalid() {} fun main() {}",
            "asyncclass requires a class declaration",
        ),
        ("#[asyncfun] fun main() {}", "main must remain synchronous"),
        (
            "use std/[async]; fun plain_function() result:None {} fun main() {async.spawn(plain_function());}",
            "requires a Task",
        ),
        (
            "use std/[async]; class Plain() {fun __new__() {}} fun main(){async.spawn_class(Plain());}",
            "asyncclass",
        ),
    ] {
        let source = if source.contains("use std/") {
            source.to_owned()
        } else {
            format!("use std/[async,asyncfun,asyncclass,asynclistener];\n{source}")
        };
        let output = Project::new(&source).check();
        assert!(!output.status.success(), "accepted {source}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn actors_can_await_other_actors_on_one_worker() {
    let project = Project::new(
        r#"
use std/[async, asyncclass, asynclistener];
#[asyncclass]
class Counter(value:i32) {
    fun __new__() {}
    #[asynclistener]
    fun add(amount:i32) result:i32 { self.value=self.value+amount; result=self.value; }
    #[asynclistener]
    fun context() result:u64 {result=async.current_task();}
}
#[asyncclass]
class Relay(destination:Actor[Counter]) {
    fun __new__() {}
    #[asynclistener]
    fun forward(amount:i32) result:i32 {result=async.await(self.destination.add(amount));}
}
fun main() {
    async.configure(1);
    var counter=async.spawn_class(Counter(value=0));
    var relay=async.spawn_class(Relay(destination=counter));
    print.newline(async.await(relay.forward(42)));
    var identity=async.await(counter.context());
    print.newline(identity!=(0:u64));
    print.newline(async.await(counter.context())==identity);
    async.shutdown(relay);
    async.shutdown(counter);
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "42\ntrue\ntrue\n");
    }
}

#[test]
fn thousands_of_language_tasks_and_many_actors_survive_native_collection() {
    let tasks = (0..2000).map(|_| "work()").collect::<Vec<_>>().join(",");
    let actors = (0..128)
        .map(|_| "async.spawn_class(Worker())")
        .collect::<Vec<_>>()
        .join(",");
    let source = format!(
        r#"
use std/[async, asyncfun, asyncclass, asynclistener];
#[asyncfun]
fun work() result:i32 {{ async.yield(); result=1; }}
#[asyncclass]
class Worker() {{
    fun __new__() {{}}
    #[asynclistener]
    fun answer() result:i32 {{ result=1; }}
}}
fun main() {{
    async.configure(3);
    var tasks=List[{tasks}];
    var total=0;
    for value in async.join(tasks) {{total=total+value;}}
    print.newline(total);
    var workers=List[{actors}];
    total=0;
    for worker in workers {{var address=worker;total=total+async.await(address.answer());async.shutdown(address);}}
    print.newline(total);
}}
"#
    );
    let project = Project::new(&source);
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "2000\n128\n");
    }
}

#[test]
fn async_functions_and_actor_types_resolve_across_modules() {
    let project = Project::new(
        r#"
pack workers;
pack std/async;
use std/[async];
use workers:[answer,Counter];
fun main() {
    async.configure(2);
    print.newline(async.await(async.spawn(answer)));
    var counter=async.spawn_class(Counter(value=0));
    print.newline(async.await(counter.read()));
    async.shutdown(counter);
}
"#,
    );
    fs::write(
        project.0.join("code/workers.ad"),
        r#"
use std/[async,asyncfun,asyncclass,asynclistener];
#[asyncfun]
pub fun answer() result:i32 {async.yield(); result=42;}
#[asyncclass]
pub class Counter(value:i32) {
    fun __new__() {}
    #[asynclistener]
    fun read() result:i32 {result=self.value;}
}
"#,
    )
    .unwrap();
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "42\n0\n");
    }
}

#[test]
fn terminal_states_remain_correct_under_cancellation_and_failure_races() {
    let project = Project::new(
        r#"
use std/[async,asyncfun,asyncclass,asynclistener];
#[asyncfun]
fun forever() {loop {}}
#[asyncfun]
fun failure() {panic("expected failure");}
#[asyncclass]
class Worker() {
    fun __new__() {}
    #[asynclistener]
    fun slow() result:i32 {async.sleep(3600000);result=1;}
}
fun main() {
    async.configure(4);
    for index in 0..300 {
        var task=async.spawn(forever());
        async.cancel(task);
        var cancelled=try {async.await(task);};
        assert(cancelled!=None);
        assert(async.state(task)=="Cancelled");
        var failed=async.spawn(failure());
        var error=try {async.await(failed);};
        assert(error!=None);
        assert(async.state(failed)=="Failed");
    }
    var worker=async.spawn_class(Worker());
    var response=worker.slow();
    async.cancel(worker);
    var stopped=try {async.await(response);};
    assert(stopped!=None);
    assert(async.state(worker)=="Cancelled");
    print.newline("stable");
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "stable\n");
    }
}

#[test]
fn async_names_preserve_existing_classes_and_ordinary_decorators() {
    let project = Project::new(
        r#"
fun asyncfun() result:None {print.newline("ordinary decorator");}
#[asyncfun]
fun decorated() result:i32 {result=42;}
class Task(pub value:i32) {fun __new__() {}}
class Actor(pub value:i32) {fun __new__() {}}
class Channel(pub value:i32) {fun __new__() {}}
fun task_value(value:Task) result:i32 {result=value.value;}
fun actor_value(value:Actor) result:i32 {result=value.value;}
fun channel_value(value:Channel) result:i32 {result=value.value;}
fun main() {
    print.newline(decorated());
    print.newline(task_value(Task(value=1)));
    print.newline(actor_value(Actor(value=2)));
    print.newline(channel_value(Channel(value=3)));
}
"#,
    );
    for backend in backends() {
        assert_eq!(
            project.run(backend, "-O2"),
            "ordinary decorator\n42\n1\n2\n3\n"
        );
    }
}

#[test]
fn async_iteration_observes_local_mutations_like_native_iteration() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
fun native_sum() result:i32 {
    var values=List[1,2,3];
    result=0;
    for value in values {result=result+value;values[1]=9;}
}
#[asyncfun]
fun async_sum() result:i32 {
    var values=List[1,2,3];
    result=0;
    for value in values {result=result+value;values[1]=9;}
}
fun main() {
    print.newline(native_sum());
    print.newline(async.await(async_sum()));
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "13\n13\n");
    }
}

#[test]
fn async_values_and_control_flow_match_synchronous_native_behavior() {
    for body in [
        r#"
var values=List[1,2,3];
var copy=values;
copy[0]=99;
print.newline(values);
print.newline(copy);
var count=0;
while count<3 {count=count+1;}
until count>=5 {count=count+1;}
print.newline(count);
for index in -2..3 {if index==0 {continue;}print.newline(index);}
"#,
        r#"
var original=Box(value=1);
var copy=original;
copy.value=9;
print.newline(original);
print.newline(copy);
var present=0:Optional[i32];
print.newline(present!=None);
print.newline(async.unwrap(present));
var text="same":Optional[string];
var alias=text;
print.newline(text==alias);
var separate="same":Optional[string];
print.newline(text==separate);
"#,
        r#"
var text="żółw 🦀";
print.newline(text.length());
print.newline(text[0]);
var number=1.25:f128;
number=number*2;
print.newline(number);
print.newline(number.as(f64));
var selected=Choice.second;
match selected {
    Choice.first => {print.newline(1);}
    Choice.second => {print.newline(2);}
}
var failure=try {panic("expected failure");};
print.newline(failure!=None);
var division=try {var value=1/0;};
print.newline(division);
"#,
    ] {
        let source = format!(
            r#"
use std/[async,asyncfun];
class Box(pub value:i32) {{fun __new__() {{}}}}
enum Choice {{first,second}}
fun normal() result:None {{{body}}}
#[asyncfun]
fun worker() result:None {{{body}}}
fun main() {{normal();print.newline("--async--");async.await(worker());}}
"#
        );
        let project = Project::new(&source);
        for backend in backends() {
            let output = project.run(backend, "-O2");
            let (normal, asynchronous) = output.split_once("--async--\n").unwrap();
            assert_eq!(normal, asynchronous, "backend {backend}, body: {body}");
        }
    }
}

#[test]
fn async_match_uses_typed_equality_for_floats_and_optionals() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
#[asyncfun]
fun float_match(value:f64) result:int {
    match value { 0.0 => {result=1;} _ => {result=2;} }
}
#[asyncfun]
fun optional_match(value:Optional[int]) result:bool {
    match value { None => {result=true;} _ => {result=false;} }
}
#[asyncfun]
fun strings_equal() result:bool {
    var a="hello":Optional[string];
    var b="hello":Optional[string];
    result=a==b;
}
fun main() {
    print.newline(async.await(float_match(-0.0)));
    print.newline(async.await(optional_match(None)));
    print.newline(async.await(optional_match(42)));
    print.newline(async.await(strings_equal()));
}
"#,
    );
    assert_eq!(project.run("c", "-O0"), "1\ntrue\nfalse\ntrue\n");
}

#[test]
fn worker_constructs_classes_without_lifecycle_hooks() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
class Box(pub value:i32) {}
#[asyncfun]
fun compute() result:i32 {
    var boxed=Box(value=42);
    match boxed.value { 42 if true => { result=boxed.value; } _ => { result=0; } }
}
fun main() { print.newline(async.await(compute())); }
"#,
    );
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "42\n", "{backend} {level}");
        }
    }
}

#[test]
fn inferred_local_list_transfers_survive_suspension_and_keep_task_snapshots() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
#[asyncfun]
fun transferred() result:List[i32] {
    var source=List[3,4];
    var destination=source;
    async.yield();
    destination[0]=9;
    result=destination;
}
#[asyncfun]
fun snapshot(values:List[i32]) result:List[i32] {
    async.yield();
    var local=values;
    local[0]=8;
    result=local;
}
fun main() {
    async.configure(2);
    var original=List[1,2];
    var task=snapshot(original);
    original[0]=7;
    print.newline(async.await(transferred()));
    print.newline(async.await(task));
    print.newline(original);
}
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O2"), "[9, 4]\n[8, 2]\n[7, 2]\n");
    }
}

#[test]
fn class_transfers_root_release_and_cancellation_keep_owned_task_boundaries() {
    let project = Project::new(
        r#"
use std/[async, asyncfun];
class Item(pub n:i32) {}
class Empty() { pub fun value() r:i32 { r=6; } }
#[asyncfun]
fun empty() result:Empty { result=Empty(); async.yield(); }
#[asyncfun]
fun empties() result:List[Empty] { result=List[Empty(),Empty()]; async.yield(); }
#[asyncfun]
fun transferred() result:Item {
    var source=Item(n=3);
    var destination=source;
    async.yield();
    destination.n=9;
    result=destination;
}
#[asyncfun]
fun snapshot(value:Item) result:i32 { async.yield(); result=value.n; }
#[asyncfun]
fun busy(ready:Channel[i32]) result:None {
    var source=Item(n=5);
    var destination=source;
    async.send(ready,destination.n);
    loop { async.yield(); }
}
fun main() {
    async.configure(2);
    var emptyvalue=async.await(empty());
    assert(emptyvalue.value()==6);
    var emptylist=async.await(empties());
    assert(emptylist[0].value()==6);
    assert(emptylist[1].value()==6);
    var original=Item(n=1);
    var task=snapshot(original);
    original.n=7;
    var result=async.await(transferred());
    print.newline(result.n);
    print.newline(async.await(task));
    print.newline(original.n);
    var ready=async.channel():Channel[i32];
    var running=async.spawn(busy(ready));
    print.newline(async.receive(ready));
    async.cancel(running);
    var cancelled=try { async.await(running); };
    print.newline(cancelled!=None);
    print.newline(async.state(running));
    async.close(ready);
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "9\n1\n7\n5\ntrue\nCancelled\n");
        }
    }
}

#[test]
fn ownership_worker_hooks_complete_fail_and_cancel_without_suspending_cleanup() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
class Leaf(pub id:int) { fun __remove__() { print.newline(self.id); } }
class Parent(pub &child:Leaf) { fun __remove__() { print.newline(20); } }
class Broken(pub &child:Leaf) { fun __new__() { panic("construction"); } fun __remove__() { print.newline(999); } }
class Failing(pub n:int) { fun __remove__() { panic("drop failed"); } }
#[asyncfun]
fun complete() r:int { var p=Parent(child=Leaf(id=10)); async.yield(); r=1; }
#[asyncfun]
fun failed() r:int { var p=Broken(child=Leaf(id=30)); r=0; }
#[asyncfun]
fun cleanupfails() r:int { var p=Failing(n=1); r=0; }
#[asyncfun]
fun busy(ready:Channel[int]) r:None { var p=Leaf(id=40); async.send(ready,1); loop { assert(p.id==40); async.yield(); } }
fun main() {
    async.configure(1);
    print.newline(async.await(complete()));
    var failedconstruction=try { async.await(failed()); };
    assert(failedconstruction!=None);
    var faileddrop=try { async.await(cleanupfails()); };
    assert(faileddrop!=None);
    var ready=async.channel():Channel[int];
    var running=async.spawn(busy(ready));
    async.receive(ready);
    async.cancel(running);
    var cancelled=try { async.await(running); };
    assert(cancelled!=None);
    print.newline("done");
    async.close(ready);
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "20\n10\n1\n30\n40\ndone\n");
        }
    }
}

#[test]
fn ownership_worker_captures_and_heap_results_keep_independent_hook_obligations() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
class Item(pub id:int) { fun __remove__() { print.newline(self.id); } }
#[asyncfun]
fun captured(value:Item) r:int { async.yield(); r=value.id; }
#[asyncfun]
fun produced() r:Item { r=Item(id=55); async.yield(); }
#[asyncfun]
fun nested() r:int { var local=Item(id=56); r=async.await(captured(local)); }
#[asyncfun]
fun sent(channel:Channel[Item]) r:None { var local=Item(id=57); async.send(channel,local); }
fun main() {
    async.configure(1);
    var source=Item(id=50);
    assert(async.await(captured(source))==50);
    assert(source.id==50);
    assert(async.await(nested())==56);
    var channel=async.channel():Channel[Item];
    async.await(sent(channel));
    var packet=async.receive(channel);
    assert(packet.id==57);
    async.close(channel);
    var result=async.await(produced());
    assert(result.id==55);
    print.newline("done");
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            let output = project.run(backend, level);
            let lines = output.lines().collect::<Vec<_>>();
            assert_eq!(
                lines.iter().filter(|&&s| s == "50").count(),
                2,
                "{backend} {level}: {output}"
            );
            assert_eq!(
                lines.iter().filter(|&&s| s == "55").count(),
                2,
                "{backend} {level}: {output}"
            );
            for id in ["56", "57"] {
                assert_eq!(
                    lines.iter().filter(|&&s| s == id).count(),
                    2,
                    "{backend} {level}: {output}"
                );
            }
            assert_eq!(lines.iter().filter(|&&s| s == "done").count(), 1);
        }
    }
}

#[test]
fn ownership_worker_regions_and_shared_updates_release_retired_graphs() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
class Counter(pub n:int) {}
class Item(pub &counter:Counter,pub id:int) { fun __remove__() { self.counter.n=self.counter.n+1; } }
class Holder(pub &item:Item) {}
class Printed(pub id:int) { fun __remove__() { print.newline(self.id); } }
class Failing() { fun __remove__() { panic("scope cleanup"); } }
fun failedvalue() r:Failing { r=Failing(); }
#[asyncfun]
fun updated() r:int {
    var counter=Counter(n=0);
    var holder=Holder(item=None);
    var old=None:Optional[Item];
    for i in 0..2000 {
        old=holder.item;
        holder.item=Item(counter=counter,id=i);
        if old!=None { assert(old.id==i-1); }
    }
    holder.item=None;
    old=None;
    assert(counter.n==2000);
    var cells=List[None:Optional[Item]];
    for i in 0..2000 {
        old=cells[0];
        cells[0]=Item(counter=counter,id=i);
        if old!=None { assert(old.id==i-1); }
    }
    cells[0]=None;
    old=None;
    assert(counter.n==4000);
    r=counter.n;
}
#[asyncfun]
fun scoped() r:int {
    var caught=try { var local=Printed(id=60); panic("original"); };
    assert(caught!=None);
    var destructorerror=try { var failed=Failing(); };
    assert(destructorerror!=None);
    var returnederror=try { var returned=failedvalue(); };
    assert(returnederror!=None);
    if true { var branch=Printed(id=61); }
    for i in 0..2 { var local=Printed(id=70+i); if i==0 { continue; } break; }
    print.newline("scopes done");
    r=1;
}
fun main() {
    async.configure(1);
    assert(async.await(updated())==4000);
    assert(async.await(scoped())==1);
}
"#,
    );
    fs::remove_file(project.0.join("Adamantium.toml")).unwrap();
    for backend in backends() {
        for level in ["-O0", "-O2"] {
            assert_eq!(project.run(backend, level), "60\n61\n70\n71\nscopes done\n");
        }
    }
}

#[test]
fn explicit_compatibility_modes_do_not_enable_automatic_worker_hooks() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
class Item(pub n:int) { fun __remove__() { print.newline(999); } }
#[asyncfun]
fun value() r:int { var item=Item(n=7); async.yield(); r=item.n; }
fun main() { print.newline(async.await(value())); }
"#,
    );
    for mode in ["normal", "none"] {
        fs::write(project.0.join("Adamantium.toml"), format!("[profile.dev]\ngarbage-collector='{mode}'\n[profile.release]\ngarbage-collector='{mode}'\n")).unwrap();
        for backend in backends() {
            for level in ["-O0", "-O2"] {
                assert_eq!(project.run(backend, level), "7\n");
            }
        }
    }
}

#[test]
fn async_worker_returns_record_on_both_backends() {
    let project = Project::new(
        r#"
use std/[async,asyncfun];
record Result(value:i32) {}
#[asyncfun]
fun calculate() result:Result { result=Result(value=42); }
fun main() { async.configure(1); let task=calculate(); async.spawn(task); let answer=async.await(task); print.newline(answer.value); }
"#,
    );
    for backend in backends() {
        assert_eq!(project.run(backend, "-O0"), "42\n");
    }
}
