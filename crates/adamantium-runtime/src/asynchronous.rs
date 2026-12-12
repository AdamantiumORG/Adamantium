//! Isolated async execution of the compiler's typed IR. Worker values never
//! contain native managed-heap pointers; the native boundary performs deep copies.
mod interpreter;
mod native;

use interpreter::execute;
pub(super) use native::evaluate;

use adamantium_ir::typed;
use adamantium_stdlib::asynchronous::{self as host, Receiver, Runtime, Sender, Task, TaskState};
use adamantium_types::{self as types, Type, Value};
use std::collections::HashSet;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

type Program = typed::Program<Type, Value>;
type Outcome = Result<Owned, String>;
static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
static WORKERS: Mutex<Option<usize>> = Mutex::new(None);
fn runtime() -> Result<&'static Runtime, String> {
    RUNTIME
        .get_or_init(|| {
            let count = WORKERS
                .lock()
                .unwrap()
                .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
            Runtime::new(count).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}
pub(super) fn shutdown() {
    if let Some(Ok(runtime)) = RUNTIME.get() {
        runtime.shutdown();
    }
}

#[derive(Clone)]
enum Owned {
    Scalar(Type, Value),
    String(Arc<str>),
    List(Arc<Mutex<Vec<Owned>>>),
    Object(u32, Arc<Mutex<Vec<Owned>>>),
    Optional(Type, Option<Arc<Owned>>),
    Handle(Arc<Handle>),
}
impl Owned {
    fn equal(&self, other: &Self) -> Result<bool, String> {
        Ok(match (self, other) {
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Optional(_, None), Self::Optional(_, None)) => true,
            (Self::Optional(_, Some(a)), Self::Optional(_, Some(b))) => a.equal(b)?,
            (Self::Optional(_, None), _) | (_, Self::Optional(_, None)) => false,
            (Self::Scalar(ty, a), Self::Scalar(_, b)) => {
                types::operation(7, *ty, *a, *b, Value::default())?.lo != 0
            }
            (Self::List(a), Self::List(b)) => Arc::ptr_eq(a, b),
            (Self::Object(_, a), Self::Object(_, b)) => Arc::ptr_eq(a, b),
            (Self::Handle(a), Self::Handle(b)) => Arc::ptr_eq(a, b),
            _ => false,
        })
    }

    fn none() -> Self {
        Self::Scalar(Type::None, Value::default())
    }
    fn number(value: u64) -> Self {
        Self::Scalar(Type::U64, Value { lo: value, hi: 0 })
    }
    fn boolean(value: bool) -> Self {
        Self::Scalar(
            Type::Bool,
            Value {
                lo: value as u64,
                hi: 0,
            },
        )
    }
    fn string(value: impl AsRef<str>) -> Self {
        Self::String(Arc::from(value.as_ref()))
    }
    fn integer(&self) -> Result<u64, String> {
        match self {
            Self::Scalar(ty, v) if ty.integer() && v.integer(*ty) >= 0 => Ok(v.lo),
            _ => Err("expected a nonnegative integer".into()),
        }
    }
    fn scalar(&self) -> Result<Value, String> {
        match self {
            Self::Scalar(_, v) => Ok(*v),
            _ => Err("expected a scalar".into()),
        }
    }
    fn truthy(&self) -> bool {
        match self {
            Self::Scalar(Type::None, _) => false,
            Self::Scalar(Type::Bool, v) => v.lo != 0,
            Self::Optional(_, v) => v.as_ref().is_some_and(|v| v.truthy()),
            _ => true,
        }
    }
    fn present(&self) -> bool {
        !matches!(self, Self::Scalar(Type::None, _) | Self::Optional(_, None))
    }
    fn list(&self) -> Result<Vec<Owned>, String> {
        match self {
            Self::List(v) => Ok(v.lock().unwrap().clone()),
            _ => Err("expected a List".into()),
        }
    }
    fn handle(&self) -> Result<&Handle, String> {
        match self {
            Self::Handle(h) => Ok(h.as_ref()),
            _ => Err("expected an async handle".into()),
        }
    }
    fn text(&self) -> Result<String, String> {
        Ok(match self {
            Self::Scalar(t, v) => types::display(*v, *t)?,
            Self::String(v) => v.to_string(),
            Self::Optional(_, None) => "None".into(),
            Self::Optional(_, Some(v)) => v.text()?,
            Self::Object(..) => "<object>".into(),
            Self::Handle(_) => "<async handle>".into(),
            Self::List(v) => format!(
                "[{}]",
                v.lock()
                    .unwrap()
                    .iter()
                    .map(Self::text)
                    .collect::<Result<Vec<_>, _>>()?
                    .join(", ")
            ),
        })
    }
    /// Immutable strings and explicit handles can be shared; mutable aggregates
    /// are recursively copied at every task, actor, message and result boundary.
    fn assigned(&self) -> Self {
        match self {
            Self::Object(id, fields) => {
                Self::Object(*id, Arc::new(Mutex::new(fields.lock().unwrap().clone())))
            }
            Self::List(fields) => Self::List(Arc::new(Mutex::new(
                fields.lock().unwrap().iter().map(Self::assigned).collect(),
            ))),
            _ => self.clone(),
        }
    }
    fn transfer(&self) -> Outcome {
        fn copy(value: &Owned, path: &mut HashSet<usize>, depth: usize) -> Outcome {
            if depth > 256 {
                return Err("async message nesting exceeds 256 levels".into());
            }
            Ok(match value {
                Owned::Object(id, fields) => {
                    let pointer = Arc::as_ptr(fields) as usize;
                    if !path.insert(pointer) {
                        return Err("cyclic mutable objects cannot cross an async boundary".into());
                    }
                    let values = fields.lock().unwrap().clone();
                    let fields = values
                        .iter()
                        .map(|v| copy(v, path, depth + 1))
                        .collect::<Result<_, _>>()?;
                    path.remove(&pointer);
                    Owned::Object(*id, Arc::new(Mutex::new(fields)))
                }
                Owned::List(fields) => {
                    let pointer = Arc::as_ptr(fields) as usize;
                    if !path.insert(pointer) {
                        return Err("cyclic Lists cannot cross an async boundary".into());
                    }
                    let values = fields.lock().unwrap().clone();
                    let values = values
                        .iter()
                        .map(|v| copy(v, path, depth + 1))
                        .collect::<Result<_, _>>()?;
                    path.remove(&pointer);
                    Owned::List(Arc::new(Mutex::new(values)))
                }
                Owned::Optional(ty, v) => Owned::Optional(
                    *ty,
                    v.as_ref()
                        .map(|v| copy(v, path, depth + 1).map(Arc::new))
                        .transpose()?,
                ),
                other => other.clone(),
            })
        }
        copy(self, &mut HashSet::new(), 0)
    }
}

enum Handle {
    Task(Arc<LanguageTask>),
    Actor(Actor),
    Channel(Channel),
}
struct TaskResult {
    task: Option<Task<Outcome>>,
    result: Option<Outcome>,
    state: TaskState,
    waiters: Vec<Waker>,
}
struct LanguageTask {
    result: Mutex<TaskResult>,
}
impl LanguageTask {
    fn new(task: Task<Outcome>) -> Arc<Self> {
        Arc::new(Self {
            result: Mutex::new(TaskResult {
                task: Some(task),
                result: None,
                state: TaskState::Created,
                waiters: Vec::new(),
            }),
        })
    }
    fn schedule(&self) {
        if let Some(task) = &self.result.lock().unwrap().task {
            task.schedule();
        }
    }
    fn cancel(&self) {
        if let Some(task) = &self.result.lock().unwrap().task {
            task.cancel();
        }
    }
    fn state(self: &Arc<Self>) -> TaskState {
        loop {
            let result = self.result.lock().unwrap();
            let Some(task) = &result.task else {
                return result.state;
            };
            let observed = task.state();
            if !observed.is_finished() {
                return observed;
            }
            // Host completion may contain a language error. Publish its actual
            // terminal state before returning Completed/Failed to observers.
            drop(result);
            let _ = self.poll_result(&mut Context::from_waker(Waker::noop()));
        }
    }
    fn poll_result(self: &Arc<Self>, cx: &mut Context<'_>) -> Poll<Outcome> {
        let mut result = self.result.lock().unwrap();
        if let Some(value) = &result.result {
            return Poll::Ready(value.clone());
        }
        let waker = Waker::from(self.clone());
        let task = result
            .task
            .as_mut()
            .expect("pending task has a host handle");
        let polled = Pin::new(&mut *task).poll(&mut Context::from_waker(&waker));
        let state = task.state();
        match polled {
            Poll::Pending => {
                if !result.waiters.iter().any(|w| w.will_wake(cx.waker())) {
                    result.waiters.push(cx.waker().clone());
                }
                Poll::Pending
            }
            Poll::Ready(value) => {
                let value = value.map_err(|e| e.to_string()).and_then(|v| v);
                result.state = if state == TaskState::Cancelled {
                    TaskState::Cancelled
                } else if value.is_err() {
                    TaskState::Failed
                } else {
                    TaskState::Completed
                };
                result.task = None;
                result.result = Some(value.clone());
                let waiters = std::mem::take(&mut result.waiters);
                drop(result);
                for waiter in waiters {
                    waiter.wake();
                }
                Poll::Ready(value)
            }
        }
    }
    async fn value(self: Arc<Self>) -> Outcome {
        poll_fn(|cx| self.poll_result(cx)).await?.transfer()
    }
}
impl Drop for LanguageTask {
    fn drop(&mut self) {
        let result = self
            .result
            .get_mut()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(task) = &result.task
            && task.state() == TaskState::Created
        {
            // A dormant future with no language address must not keep its
            // captured message graph alive until process shutdown.
            task.cancel();
        }
    }
}
impl Wake for LanguageTask {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        let waiters = std::mem::take(&mut self.result.lock().unwrap().waiters);
        for waiter in waiters {
            waiter.wake();
        }
    }
}
struct Channel {
    ty: Type,
    sender: Sender<Owned>,
    receiver: Receiver<Owned>,
}
struct Invocation {
    name: String,
    arguments: Vec<Owned>,
    reply: Sender<Outcome>,
}
struct Actor {
    sender: Sender<Invocation>,
    task: Arc<LanguageTask>,
}
fn task(value: &Owned) -> Result<Arc<LanguageTask>, String> {
    match value.handle()? {
        Handle::Task(task) => Ok(task.clone()),
        Handle::Actor(actor) => Ok(actor.task.clone()),
        _ => Err("expected Task handle".into()),
    }
}

fn find(program: &Program, name: &str) -> Result<usize, String> {
    program
        .functions
        .iter()
        .position(|f| f.name == name)
        .ok_or_else(|| format!("async function '{name}' is missing"))
}
fn immediate_name(name: &str) -> bool {
    name.starts_with("$async.create.")
        || name.starts_with("$async.listen.")
        || name.starts_with("$async.spawn_class.")
        || name.starts_with("$async.channel.")
        || matches!(
            name,
            "$async.configure"
                | "$async.spawn"
                | "$async.cancel"
                | "$async.is_finished"
                | "$async.state"
                | "$async.error"
                | "$async.close"
                | "$async.spawn_many"
        )
}
fn immediate(program: &Arc<Program>, name: &str, args: Vec<Owned>) -> Outcome {
    match name {
        "$async.spawn" => {
            task(&args[0])?.schedule();
            return Ok(args[0].clone());
        }
        "$async.cancel" => {
            task(&args[0])?.cancel();
            return Ok(Owned::none());
        }
        "$async.state" => return Ok(Owned::string(format!("{:?}", task(&args[0])?.state()))),
        "$async.is_finished" => return Ok(Owned::boolean(task(&args[0])?.state().is_finished())),
        "$async.error" => {
            let task = task(&args[0])?;
            let error = if task.state().is_finished() {
                task.result
                    .lock()
                    .unwrap()
                    .result
                    .as_ref()
                    .and_then(|v| v.as_ref().err())
                    .cloned()
            } else {
                None
            };
            return Ok(Owned::Optional(
                Type::String,
                error.map(|e| Arc::new(Owned::string(e))),
            ));
        }
        "$async.spawn_many" => {
            for value in args[0].list()? {
                task(&value)?.schedule();
            }
            return Ok(args[0].clone());
        }
        "$async.close" => {
            let Handle::Channel(channel) = args[0].handle()? else {
                return Err("expected channel".into());
            };
            channel.sender.close();
            return Ok(Owned::none());
        }
        _ => {}
    }
    if let Some(name) = name.strip_prefix("$async.create.") {
        let index = find(program, name)?;
        let args = args
            .iter()
            .map(Owned::transfer)
            .collect::<Result<Vec<_>, _>>()?;
        let program = program.clone();
        let task = runtime()?.create(async move { execute(program, index, args, 0).await });
        return Ok(Owned::Handle(Arc::new(Handle::Task(LanguageTask::new(
            task,
        )))));
    }
    if let Some(inner) = name.strip_prefix("$async.channel.") {
        let ty = Type::from_id(inner.parse().map_err(|_| "invalid channel type")?)
            .ok_or("invalid channel type")?;
        let capacity = args
            .first()
            .map(Owned::integer)
            .transpose()?
            .filter(|v| *v != 0)
            .map(|v| v as usize);
        let (sender, receiver) = host::channel(capacity).map_err(|e| e.to_string())?;
        return Ok(Owned::Handle(Arc::new(Handle::Channel(Channel {
            ty,
            sender,
            receiver,
        }))));
    }
    if name == "$async.configure" {
        let count = args[0].integer()? as usize;
        if count == 0 || count > 1024 {
            return Err("worker count must be between 1 and 1024".into());
        }
        let mut workers = WORKERS.lock().unwrap();
        if RUNTIME.get().is_some() {
            return Err("configure the async runtime before creating any tasks".into());
        }
        *workers = Some(count);
        return Ok(Owned::none());
    }
    if name == "$async.shutdown" && args.is_empty() {
        shutdown();
        return Ok(Owned::none());
    }
    if let Some(id) = name.strip_prefix("$async.spawn_class.") {
        let id: u32 = id.parse().map_err(|_| "invalid actor type")?;
        let state = args[0].transfer()?;
        let Owned::Object(actual, _) = state else {
            return Err("expected class state".into());
        };
        if id != actual {
            return Err("actor class mismatch".into());
        }
        let (sender, receiver) = host::channel::<Invocation>(None).map_err(|e| e.to_string())?;
        let program = program.clone();
        let task = runtime()?.spawn(async move {
            while let Some(message) = receiver.receive().await.map_err(|e| e.to_string())? {
                let index = find(&program, &message.name)?;
                let mut args = vec![state.clone()];
                args.extend(message.arguments);
                match execute(program.clone(), index, args, 0).await {
                    Ok(value) => {
                        // A cancelled response handle does not stop the actor.
                        let _ = message.reply.try_send(Ok(value.transfer()?));
                    }
                    Err(error) => {
                        let _ = message.reply.try_send(Err(error.clone()));
                        return Err(error);
                    }
                }
                host::yield_now().await;
            }
            Ok(Owned::none())
        });
        return Ok(Owned::Handle(Arc::new(Handle::Actor(Actor {
            sender,
            task: LanguageTask::new(task),
        }))));
    }
    if let Some(name) = name.strip_prefix("$async.listen.") {
        let Handle::Actor(actor) = args[0].handle()? else {
            return Err("listener requires actor address".into());
        };
        let arguments = args[1..]
            .iter()
            .map(Owned::transfer)
            .collect::<Result<Vec<_>, _>>()?;
        let (reply, response) = host::channel(None).map_err(|e| e.to_string())?;
        actor
            .sender
            .try_send(Invocation {
                name: name.into(),
                arguments,
                reply,
            })
            .map_err(|_| "actor is closed or failed")?;
        let task = runtime()?.spawn(async move {
            response
                .receive()
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "actor stopped without responding".to_string())?
        });
        return Ok(Owned::Handle(Arc::new(Handle::Task(LanguageTask::new(
            task,
        )))));
    }
    Err(format!("unsupported immediate async operation '{name}'"))
}

async fn intrinsic(program: &Arc<Program>, name: &str, args: Vec<Owned>) -> Outcome {
    if immediate_name(name) {
        return immediate(program, name, args);
    }
    Ok(match name {
        "$async.await" => task(&args[0])?.value().await?,
        "$async.sleep" => {
            runtime()?
                .sleep(Duration::from_millis(args[0].integer()?))
                .await
                .map_err(|e| e.to_string())?;
            Owned::none()
        }
        "$async.yield" => {
            host::yield_now().await;
            Owned::none()
        }
        "$async.current_worker" => {
            Owned::number(host::current_worker().map_or(0, |v| v as u64 + 1))
        }
        "$async.current_task" => Owned::number(host::current_task().unwrap_or(0)),
        "$async.send" => {
            let Handle::Channel(channel) = args[0].handle()? else {
                return Err("expected channel".into());
            };
            channel
                .sender
                .send(args[1].transfer()?)
                .await
                .map_err(|e| e.to_string())?;
            Owned::none()
        }
        "$async.receive" => {
            let Handle::Channel(channel) = args[0].handle()? else {
                return Err("expected channel".into());
            };
            let value = channel
                .receiver
                .receive()
                .await
                .map_err(|e| e.to_string())?;
            Owned::Optional(
                channel.ty,
                value.map(|v| v.transfer().map(Arc::new)).transpose()?,
            )
        }
        "$async.join" => {
            let values = args[0].list()?;
            for value in &values {
                task(value)?.schedule();
            }
            let mut output = Vec::new();
            let mut failure = None;
            for value in values {
                match task(&value)?.value().await {
                    Ok(value) => output.push(value),
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                    }
                }
            }
            if let Some(error) = failure {
                return Err(error);
            }
            Owned::List(Arc::new(Mutex::new(output)))
        }
        "$async.shutdown" => {
            if args.is_empty() {
                return Err("global runtime shutdown must be called from main".into());
            }
            let Handle::Actor(actor) = args[0].handle()? else {
                return Err("expected actor".into());
            };
            actor.sender.close();
            actor.task.clone().value().await?;
            Owned::none()
        }
        _ => return Err(format!("unknown async operation '{name}'")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[test]
    fn unreachable_dormant_language_tasks_release_their_captures_without_running() {
        let runtime = Runtime::new(1).unwrap();
        let ran = Arc::new(AtomicUsize::new(0));
        for _ in 0..1000 {
            let ran = ran.clone();
            drop(LanguageTask::new(runtime.create(async move {
                ran.fetch_add(1, Ordering::SeqCst);
                Ok(Owned::none())
            })));
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while runtime.active_tasks() != 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "dormant captures were retained"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(ran.load(Ordering::SeqCst), 0);
    }
}
