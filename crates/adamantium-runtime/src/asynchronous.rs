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

#[derive(Default)]
struct CleanupErrors(Mutex<Vec<String>>);
impl std::ops::Deref for CleanupErrors {
    type Target = Mutex<Vec<String>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Drop for CleanupErrors {
    fn drop(&mut self) {
        // Cancellation has no language result frame to receive an error. Report
        // remaining failures after all callbacks have finished, without panicking.
        use std::io::Write;
        for error in self
            .0
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = writeln!(
                std::io::stderr().lock(),
                "Adamantium async cleanup failed: {error}"
            );
        }
    }
}

/// The existing Arc ownership of a worker snapshot is also its lifecycle owner.
/// Drop runs the language hook synchronously before releasing nested fields.
struct WorkerObject {
    fields: Mutex<Vec<Owned>>,
    program: Arc<Program>,
    class: u32,
    armed: std::sync::atomic::AtomicBool,
    initialized: std::sync::atomic::AtomicBool,
    contained: std::sync::atomic::AtomicBool,
    errors: Arc<CleanupErrors>,
}
impl std::ops::Deref for WorkerObject {
    type Target = Mutex<Vec<Owned>>;
    fn deref(&self) -> &Self::Target {
        &self.fields
    }
}
impl WorkerObject {
    fn new(
        class: u32,
        fields: Vec<Owned>,
        program: Arc<Program>,
        armed: bool,
        errors: Arc<CleanupErrors>,
    ) -> Self {
        for value in &fields {
            value.mark_contained();
        }
        Self {
            fields: Mutex::new(fields),
            program,
            class,
            armed: std::sync::atomic::AtomicBool::new(armed),
            initialized: std::sync::atomic::AtomicBool::new(armed),
            contained: std::sync::atomic::AtomicBool::new(false),
            errors,
        }
    }
    fn copy(&self, fields: Vec<Owned>) -> Self {
        Self::new(
            self.class,
            fields,
            self.program.clone(),
            self.initialized.load(std::sync::atomic::Ordering::Acquire),
            self.errors.clone(),
        )
    }
}
impl Drop for WorkerObject {
    fn drop(&mut self) {
        let fields = std::mem::take(self.fields.get_mut().unwrap_or_else(|e| e.into_inner()));
        let hook = self
            .armed
            .swap(false, std::sync::atomic::Ordering::AcqRel)
            .then(|| {
                self.program.classes[self.class as usize]
                    .remove_hook
                    .as_deref()
            })
            .flatten();
        let Some(hook) = hook else {
            for mut field in fields.into_iter().rev() {
                field.bind_cleanup(&self.errors);
                drop(field);
            }
            return;
        };
        let receiver = Owned::Object(
            self.class,
            Arc::new(Self::new(
                self.class,
                fields,
                self.program.clone(),
                false,
                self.errors.clone(),
            )),
        );
        if let Err(error) = interpreter::cleanup(self.program.clone(), hook, receiver.clone()) {
            self.errors
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(error);
        }
        // The temporary receiver is disarmed. Its final drop releases children
        // only after the parent hook, and aliases keep their own Arc owners.
        if let Owned::Object(_, object) = &receiver {
            let mut fields = object.fields.lock().unwrap_or_else(|e| e.into_inner());
            // Do not clear fields retained by a hook-created alias.
            if Arc::strong_count(object) == 1 {
                while let Some(mut value) = fields.pop() {
                    value.bind_cleanup(&self.errors);
                    drop(value);
                }
            }
        }
    }
}

struct WorkerList(Mutex<Vec<Owned>>, Option<Type>);
impl WorkerList {
    fn new(values: Vec<Owned>) -> Self {
        let ty = values.first().and_then(|v| {
            if let Owned::Scalar(ty, _) = v {
                Some(*ty)
            } else {
                None
            }
        });
        Self::typed(values, ty)
    }
    fn typed(values: Vec<Owned>, ty: Option<Type>) -> Self {
        for value in &values {
            value.mark_contained();
        }
        Self(Mutex::new(values), ty)
    }
}
impl std::ops::Deref for WorkerList {
    type Target = Mutex<Vec<Owned>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl Drop for WorkerList {
    fn drop(&mut self) {
        let values = self.0.get_mut().unwrap_or_else(|e| e.into_inner());
        while let Some(value) = values.pop() {
            drop(value);
        }
    }
}

#[derive(Clone)]
enum Owned {
    Scalar(Type, Value),
    List(Arc<WorkerList>),
    Object(u32, Arc<WorkerObject>),
    Enum(u32, u32, Arc<Vec<Owned>>),
    Optional(Type, Option<Arc<Owned>>),
    Handle(Arc<Handle>),
}
impl Owned {
    fn object(&self) -> Option<&WorkerObject> {
        if let Self::Object(_, object) = self {
            Some(object)
        } else {
            None
        }
    }

    fn equal(&self, other: &Self) -> Result<bool, String> {
        Ok(match (self, other) {
            (Self::Optional(_, None), Self::Optional(_, None)) => true,
            (Self::Optional(_, Some(a)), Self::Optional(_, Some(b))) => a.equal(b)?,
            (Self::Optional(_, None), _) | (_, Self::Optional(_, None)) => false,
            (Self::Scalar(ty, a), Self::Scalar(_, b)) => {
                types::operation(7, *ty, *a, *b, Value::default())?.lo != 0
            }
            (Self::List(a), Self::List(b)) => {
                if Arc::ptr_eq(a, b) {
                    true
                } else {
                    let a = a.lock().unwrap().clone();
                    let b = b.lock().unwrap().clone();
                    if a.len() != b.len() {
                        false
                    } else {
                        let mut equal = true;
                        for (a, b) in a.iter().zip(&b) {
                            if !a.equal(b)? {
                                equal = false;
                                break;
                            }
                        }
                        equal
                    }
                }
            }
            (Self::Object(_, a), Self::Object(_, b)) => Arc::ptr_eq(a, b),
            (Self::Enum(a_id, a_tag, a), Self::Enum(b_id, b_tag, b)) => {
                a_id == b_id
                    && a_tag == b_tag
                    && a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .try_fold(true, |equal, (a, b)| Ok::<_, String>(equal && a.equal(b)?))?
            }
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
        Self::List(Arc::new(WorkerList::typed(
            value
                .as_ref()
                .chars()
                .map(|c| {
                    Self::Scalar(
                        Type::Char,
                        Value {
                            lo: c as u32 as u64,
                            hi: 0,
                        },
                    )
                })
                .collect(),
            Some(Type::Char),
        )))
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
            Self::Optional(_, None) => "None".into(),
            Self::Optional(_, Some(v)) => v.text()?,
            Self::Object(..) => "<object>".into(),
            Self::Enum(id, variant, fields) => {
                let mut text = format!("enum#{id}.{variant}");
                if !fields.is_empty() {
                    text.push('(');
                    text.push_str(
                        &fields
                            .iter()
                            .map(Self::text)
                            .collect::<Result<Vec<_>, _>>()?
                            .join(", "),
                    );
                    text.push(')');
                }
                text
            }
            Self::Handle(_) => "<async handle>".into(),
            Self::List(v) if v.1 == Some(Type::Char) => {
                let values = v.lock().unwrap();
                let mut text = String::with_capacity(values.len());
                for value in values.iter() {
                    let Self::Scalar(Type::Char, value) = value else {
                        return Err("invalid character List element".into());
                    };
                    text.push(types::scalar(*value)?);
                }
                text
            }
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
    /// Explicit handles can be shared; mutable aggregates
    /// are recursively copied at every task, actor, message and result boundary.
    fn assigned(&self) -> Self {
        match self {
            Self::Object(id, fields) => {
                Self::Object(*id, Arc::new(fields.copy(fields.lock().unwrap().clone())))
            }
            Self::Enum(id, variant, fields) => Self::Enum(
                *id,
                *variant,
                Arc::new(fields.iter().map(Self::assigned).collect()),
            ),
            Self::List(fields) => Self::List(Arc::new(WorkerList::new(
                fields.lock().unwrap().iter().map(Self::assigned).collect(),
            ))),
            _ => self.clone(),
        }
    }
    fn mark_contained(&self) {
        match self {
            Self::Object(_, object) => {
                object
                    .contained
                    .store(true, std::sync::atomic::Ordering::Release);
            }
            Self::List(values) => {
                for value in values.lock().unwrap().iter() {
                    value.mark_contained();
                }
            }
            Self::Optional(_, Some(value)) => value.mark_contained(),
            Self::Enum(_, _, values) => {
                for value in values.iter() {
                    value.mark_contained();
                }
            }
            _ => {}
        }
    }
    fn bind_cleanup(&mut self, errors: &Arc<CleanupErrors>) {
        match self {
            Self::Object(_, object) => {
                if let Some(object) = Arc::get_mut(object) {
                    object.errors = errors.clone();
                    for field in object.fields.get_mut().unwrap_or_else(|e| e.into_inner()) {
                        field.bind_cleanup(errors);
                    }
                }
            }
            Self::List(values) => {
                if let Some(values) = Arc::get_mut(values) {
                    for value in values.0.get_mut().unwrap_or_else(|e| e.into_inner()) {
                        value.bind_cleanup(errors);
                    }
                }
            }
            Self::Optional(_, Some(value)) => {
                if let Some(value) = Arc::get_mut(value) {
                    value.bind_cleanup(errors);
                }
            }
            Self::Enum(_, _, values) => {
                if let Some(values) = Arc::get_mut(values) {
                    for value in values {
                        value.bind_cleanup(errors);
                    }
                }
            }
            _ => {}
        }
    }
    fn into_transfer(self) -> Outcome {
        let result = self.transfer()?;
        fn donate(value: &Owned) {
            match value {
                Owned::Object(_, object) if Arc::strong_count(object) == 1 => {
                    object
                        .armed
                        .store(false, std::sync::atomic::Ordering::Release);
                    for field in object.lock().unwrap().iter() {
                        donate(field);
                    }
                }
                Owned::List(values) if Arc::strong_count(values) == 1 => {
                    for value in values.lock().unwrap().iter() {
                        donate(value);
                    }
                }
                Owned::Enum(_, _, values) if Arc::strong_count(values) == 1 => {
                    for value in values.iter() {
                        donate(value);
                    }
                }
                _ => {}
            }
        }
        donate(&self);
        Ok(result)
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
                    Owned::Object(*id, Arc::new(value.object().expect("object").copy(fields)))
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
                    Owned::List(Arc::new(WorkerList::typed(values, fields.1)))
                }
                Owned::Enum(id, variant, fields) => Owned::Enum(
                    *id,
                    *variant,
                    Arc::new(
                        fields
                            .iter()
                            .map(|field| copy(field, path, depth + 1))
                            .collect::<Result<_, _>>()?,
                    ),
                ),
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
                Type::List(Type::CHAR_ID),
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
            .into_iter()
            .map(Owned::into_transfer)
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
        let state = args
            .into_iter()
            .next()
            .ok_or("missing actor state")?
            .into_transfer()?;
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
                        let _ = message.reply.try_send(Ok(value.into_transfer()?));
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
        let sender = actor.sender.clone();
        let actor_task = actor.task.clone();
        let arguments = args
            .into_iter()
            .skip(1)
            .map(Owned::into_transfer)
            .collect::<Result<Vec<_>, _>>()?;
        let (reply, response) = host::channel(None).map_err(|e| e.to_string())?;
        sender
            .try_send(Invocation {
                name: name.into(),
                arguments,
                reply,
            })
            .map_err(|_| "actor is closed or failed")?;
        let task = runtime()?.spawn(async move {
            let response = response
                .receive()
                .await
                .map_err(|e| e.to_string())
                .and_then(|value| {
                    value.ok_or_else(|| "actor stopped without responding".to_string())
                })
                .and_then(|value| value);
            if response.is_err() {
                // Dropping an in-flight reply closes the channel before the
                // executor publishes cancellation. Wait for actor cleanup and
                // terminal publication before exposing a failed response.
                let _ = poll_fn(|cx| actor_task.poll_result(cx)).await;
            }
            response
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
            let sender = channel.sender.clone();
            let payload = args
                .into_iter()
                .nth(1)
                .ok_or("missing channel payload")?
                .into_transfer()?;
            sender.send(payload).await.map_err(|e| e.to_string())?;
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
                value.map(|v| v.into_transfer().map(Arc::new)).transpose()?,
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
            Owned::List(Arc::new(WorkerList::new(output)))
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
