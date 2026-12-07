//! Isolated async execution of the compiler's typed IR. Worker values never
//! contain native managed-heap pointers; the native boundary performs deep copies.
use adamantium_ir::typed::{
    self, ArithmeticOperator as Arithmetic, ComparisonOperator as Comparison, LogicalOperator,
    ValueTest,
};
use adamantium_stdlib::asynchronous::{self as host, Receiver, Runtime, Sender, Task, TaskState};
use adamantium_types::{self as types, Type, Value};
use std::collections::{HashMap, HashSet};
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

type Program = typed::Program<Type, Value>;
type Expression = typed::Expression<Type, Value>;
type Kind = typed::ExpressionKind<Type, Value>;
type Statement = typed::Statement<Type, Value>;
type Outcome = Result<Owned, String>;
type Work<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;
static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
static WORKERS: Mutex<Option<usize>> = Mutex::new(None);
type Images = Mutex<HashMap<(u64, u64), Arc<Program>>>;
static IMAGES: OnceLock<Images> = OnceLock::new();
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
    fn handle(&self) -> Result<Arc<Handle>, String> {
        match self {
            Self::Handle(h) => Ok(h.clone()),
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
    match &*value.handle()? {
        Handle::Task(task) => Ok(task.clone()),
        Handle::Actor(actor) => Ok(actor.task.clone()),
        _ => Err("expected Task handle".into()),
    }
}

/// The caller owns all native roots for the duration of this synchronous copy.
unsafe fn import(value: Value, ty: Type, program: &Program, depth: usize) -> Outcome {
    if depth > 256 {
        return Err("cyclic or deeply nested native value cannot be transferred".into());
    }
    Ok(match ty {
        Type::String => Owned::String(Arc::from(unsafe { super::string_value(value)? })),
        Type::Class(id) => {
            let class = program.classes.get(id as usize).ok_or("invalid class")?;
            if value.lo == 0 && !class.fields.is_empty() {
                return Err("invalid class pointer".into());
            }
            let mut fields = Vec::new();
            for (index, field) in class.fields.iter().enumerate() {
                fields.push(unsafe {
                    import(
                        *(value.lo as *const Value).add(index),
                        field.ty,
                        program,
                        depth + 1,
                    )?
                });
            }
            Owned::Object(id, Arc::new(Mutex::new(fields)))
        }
        Type::List(inner) => {
            let ty = Type::from_id(inner).ok_or("invalid List type")?;
            let mut fields = Vec::new();
            if value.hi != 0 && value.lo == 0 {
                return Err("invalid List pointer".into());
            }
            for index in 0..value.hi as usize {
                fields.push(unsafe {
                    import(
                        *(value.lo as *const Value).add(index),
                        ty,
                        program,
                        depth + 1,
                    )?
                });
            }
            Owned::List(Arc::new(Mutex::new(fields)))
        }
        Type::Optional(inner) => {
            let ty = Type::from_id(inner).ok_or("invalid Optional type")?;
            Owned::Optional(
                ty,
                if value.hi == 0 {
                    None
                } else {
                    let payload = if ty.wide_optional_value() {
                        if value.lo == 0 {
                            return Err("invalid optional pointer".into());
                        }
                        unsafe { *(value.lo as *const Value) }
                    } else {
                        Value {
                            lo: value.lo,
                            hi: 0,
                        }
                    };
                    Some(Arc::new(unsafe {
                        import(payload, ty, program, depth + 1)?
                    }))
                },
            )
        }
        Type::Task(_) | Type::Actor(_) | Type::Channel(_) => {
            Owned::Handle(types::resource::<Arc<Handle>>(value).ok_or("expired async handle")?)
        }
        Type::Offset(_) => return Err("EASYNC001: offsets cannot cross an async boundary".into()),
        _ => Owned::Scalar(ty, value),
    })
}
fn export(value: Owned) -> Result<Value, String> {
    Ok(match value {
        Owned::Scalar(_, value) => value,
        Owned::String(value) => types::managed_string(value.as_bytes().into()),
        Owned::Handle(value) => types::managed_resource(value),
        Owned::Object(_, fields) => {
            let fields = fields
                .lock()
                .unwrap()
                .clone()
                .into_iter()
                .map(export)
                .collect::<Result<Vec<_>, _>>()?;
            Value {
                lo: types::managed_object(fields.into_boxed_slice()) as u64,
                hi: 0,
            }
        }
        Owned::List(fields) => {
            let fields = fields
                .lock()
                .unwrap()
                .clone()
                .into_iter()
                .map(export)
                .collect::<Result<Vec<_>, _>>()?;
            Value {
                hi: fields.len() as u64,
                lo: types::managed_object(fields.into_boxed_slice()) as u64,
            }
        }
        Owned::Optional(_, None) => Value::default(),
        Owned::Optional(ty, Some(value)) => {
            types::convert(export((*value).clone())?, ty, Type::Optional(ty.id()))?
        }
    })
}

/// `a` points to immutable compiler-emitted IR bytes for the process lifetime;
/// `b` is the operation name and `c` points to rooted native arguments.
pub(super) unsafe fn evaluate(request: &super::Request) -> Result<Value, String> {
    let key = (request.a.lo, request.a.hi);
    let program = {
        let mut images = IMAGES.get_or_init(Default::default).lock().unwrap();
        if let Some(program) = images.get(&key) {
            program.clone()
        } else {
            if key.0 == 0 {
                return Err("invalid async IR image pointer".into());
            }
            let image = unsafe { std::slice::from_raw_parts(key.0 as *const u8, key.1 as usize) };
            let program = Arc::new(Program::from_async_image(image)?);
            images.insert(key, program.clone());
            program
        }
    };
    let name = unsafe { super::string_value(request.b)? }.to_string();
    let count = request.c.hi as usize;
    let args = if count == 0 {
        &[][..]
    } else {
        if request.c.lo == 0 {
            return Err("invalid async arguments".into());
        }
        unsafe { std::slice::from_raw_parts(request.c.lo as *const Value, count) }
    };
    if name == "$async.current_worker" || name == "$async.current_task" {
        return export(Owned::number(0));
    }
    let mut owned = Vec::new();
    let callable = name
        .strip_prefix("$async.create.")
        .or_else(|| name.strip_prefix("$async.listen."));
    if let Some(function) = callable {
        let function = program
            .functions
            .iter()
            .find(|f| f.name == function)
            .ok_or("missing async function")?;
        for (index, arg) in args.iter().enumerate() {
            let ty = if name.starts_with("$async.listen.") && index == 0 {
                Type::Actor(0)
            } else {
                function.types[index]
            };
            owned.push(unsafe { import(*arg, ty, &program, 0)? });
        }
    } else if let Some(id) = name.strip_prefix("$async.spawn_class.") {
        owned.push(unsafe {
            import(
                args[0],
                Type::Class(id.parse().map_err(|_| "invalid actor class")?),
                &program,
                0,
            )?
        });
    } else if name == "$async.join" || name == "$async.spawn_many" {
        owned.push(unsafe {
            import(
                args[0],
                Type::List(Type::Task(Type::None.id()).id()),
                &program,
                0,
            )?
        });
    } else if name == "$async.send" {
        let channel = unsafe { import(args[0], Type::Channel(Type::None.id()), &program, 0)? };
        let Handle::Channel(handle) = &*channel.handle()? else {
            return Err("expected channel".into());
        };
        owned.push(channel.clone());
        owned.push(unsafe { import(args[1], handle.ty, &program, 0)? });
    } else {
        for arg in args {
            let ty = if matches!(name.as_str(), "$async.sleep" | "$async.configure")
                || name.starts_with("$async.channel.")
            {
                Type::U64
            } else {
                Type::Task(Type::None.id())
            };
            owned.push(unsafe { import(*arg, ty, &program, 0)? });
        }
    }
    // Operations which construct dormant tasks or enqueue messages must happen
    // before scheduling the blocking main-thread bridge.
    if immediate_name(&name) || name == "$async.shutdown" && owned.is_empty() {
        return export(immediate(&program, &name, owned)?);
    }
    let value = runtime()?
        .spawn(async move { intrinsic(&program, &name, owned).await })
        .join()
        .map_err(|e| e.to_string())??;
    export(value)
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
            let handle = args[0].handle()?;
            let Handle::Channel(channel) = &*handle else {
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
        let handle = args[0].handle()?;
        let Handle::Actor(actor) = &*handle else {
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
            let handle = args[0].handle()?;
            let Handle::Channel(channel) = &*handle else {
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
            let handle = args[0].handle()?;
            let Handle::Channel(channel) = &*handle else {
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
            let handle = args[0].handle()?;
            let Handle::Actor(actor) = &*handle else {
                return Err("expected actor".into());
            };
            actor.sender.close();
            actor.task.clone().value().await?;
            Owned::none()
        }
        _ => return Err(format!("unknown async operation '{name}'")),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Next,
    Return,
    Break,
    Continue,
}
struct Frame {
    locals: Vec<Owned>,
    depth: usize,
}
fn execute(
    program: Arc<Program>,
    index: usize,
    args: Vec<Owned>,
    depth: usize,
) -> Work<'static, Owned> {
    Box::pin(async move {
        if depth >= 256 {
            return Err("async call nesting exceeds 256 frames".into());
        }
        let function = program
            .functions
            .get(index)
            .ok_or("invalid async function index")?;
        if args.len() != function.parameters {
            return Err("async argument count mismatch".into());
        }
        let mut frame = Frame {
            locals: vec![Owned::none(); function.types.len()],
            depth,
        };
        for (slot, value) in args.into_iter().enumerate() {
            frame.locals[slot] = value;
        }
        block(&program, &function.instructions, &mut frame).await?;
        Ok(function
            .result
            .map_or_else(Owned::none, |slot| frame.locals[slot].clone()))
    })
}
fn expression<'a>(
    program: &'a Arc<Program>,
    e: &'a Expression,
    frame: &'a mut Frame,
) -> Work<'a, Owned> {
    Box::pin(async move {
        Ok(match &e.kind {
            Kind::Constant(v) => {
                if let Type::Optional(inner) = e.ty {
                    let inner = Type::from_id(inner).ok_or("invalid Optional")?;
                    Owned::Optional(
                        inner,
                        if v.hi == 0 {
                            None
                        } else {
                            Some(Arc::new(Owned::Scalar(inner, Value { lo: v.lo, hi: 0 })))
                        },
                    )
                } else {
                    Owned::Scalar(e.ty, *v)
                }
            }
            Kind::String(bytes) => {
                Owned::string(std::str::from_utf8(bytes).map_err(|_| "invalid string")?)
            }
            Kind::Variable(slot) => frame.locals[*slot].clone(),
            Kind::Call(name, args) => {
                let mut values = Vec::new();
                for arg in args {
                    values.push(expression(program, arg, frame).await?.assigned());
                }
                if name.starts_with("$async.") {
                    intrinsic(program, name, values).await?
                } else if name == "$input" || program.package_functions.contains_key(name) {
                    return Err(
                        "blocking input and package calls are unavailable in async workers".into(),
                    );
                } else {
                    execute(
                        program.clone(),
                        find(program, name)?,
                        values,
                        frame.depth + 1,
                    )
                    .await?
                }
            }
            Kind::MethodCall(name, object, args) => {
                let mut values = vec![expression(program, object, frame).await?];
                for arg in args {
                    values.push(expression(program, arg, frame).await?.assigned());
                }
                execute(
                    program.clone(),
                    find(program, name)?,
                    values,
                    frame.depth + 1,
                )
                .await?
            }
            Kind::Construct(id, fields, constructor) => {
                let mut values = Vec::new();
                for field in fields {
                    values.push(expression(program, field, frame).await?.assigned());
                }
                let object = Owned::Object(*id, Arc::new(Mutex::new(values)));
                execute(
                    program.clone(),
                    find(program, constructor)?,
                    vec![object.clone()],
                    frame.depth + 1,
                )
                .await?;
                object
            }
            Kind::Field(object, index) => {
                let object = expression(program, object, frame).await?;
                let Owned::Object(_, fields) = object else {
                    return Err("invalid object field".into());
                };
                fields
                    .lock()
                    .unwrap()
                    .get(*index)
                    .cloned()
                    .ok_or("invalid object field")?
            }
            Kind::List(values) => {
                let mut out = Vec::new();
                for v in values {
                    out.push(expression(program, v, frame).await?.assigned());
                }
                Owned::List(Arc::new(Mutex::new(out)))
            }
            Kind::StringLength(value, _) => {
                let Owned::String(value) = expression(program, value, frame).await? else {
                    return Err("expected string".into());
                };
                Owned::number(value.chars().count() as u64)
            }
            Kind::Index(list, index, _) => {
                let list = expression(program, list, frame).await?;
                let index = expression(program, index, frame).await?.integer()? as usize;
                match list {
                    Owned::List(values) => values
                        .lock()
                        .unwrap()
                        .get(index)
                        .cloned()
                        .ok_or("List index out of bounds")?,
                    Owned::String(value) => Owned::string(
                        value
                            .chars()
                            .nth(index)
                            .ok_or("string index out of bounds")?
                            .to_string(),
                    ),
                    _ => return Err("expected List or string".into()),
                }
            }
            Kind::Convert(value) => {
                let source = expression(program, value, frame).await?;
                if let Type::Optional(inner) = e.ty {
                    let inner = Type::from_id(inner).ok_or("invalid Optional")?;
                    if matches!(source, Owned::Scalar(Type::None, _)) {
                        Owned::Optional(inner, None)
                    } else {
                        Owned::Optional(inner, Some(Arc::new(source)))
                    }
                } else {
                    Owned::Scalar(e.ty, types::convert(source.scalar()?, value.ty, e.ty)?)
                }
            }
            Kind::Unwrap(value, _) => match expression(program, value, frame).await? {
                Owned::Optional(_, Some(value)) => (*value).clone(),
                _ => return Err("cannot unwrap None".into()),
            },
            Kind::Negate(value) => Owned::Scalar(
                e.ty,
                types::operation(
                    4,
                    e.ty,
                    expression(program, value, frame).await?.scalar()?,
                    Value::default(),
                    Value::default(),
                )?,
            ),
            Kind::Not(value) => Owned::boolean(!expression(program, value, frame).await?.truthy()),
            Kind::Test(test, value) => {
                let value = expression(program, value, frame).await?;
                Owned::boolean(if *test == ValueTest::Present {
                    value.present()
                } else {
                    value.truthy()
                })
            }
            Kind::Logical(op, left, right) => {
                let left = expression(program, left, frame).await?.truthy();
                Owned::boolean(match op {
                    LogicalOperator::And => {
                        left && expression(program, right, frame).await?.truthy()
                    }
                    LogicalOperator::Or => {
                        left || expression(program, right, frame).await?.truthy()
                    }
                })
            }
            Kind::Binary(op, left, right) => {
                let a = expression(program, left, frame).await?;
                let b = expression(program, right, frame).await?;
                if let (Owned::String(a), Owned::String(b)) = (&a, &b) {
                    Owned::string(format!("{a}{b}"))
                } else {
                    let op = match op {
                        Arithmetic::Add => 0,
                        Arithmetic::Subtract => 1,
                        Arithmetic::Multiply => 2,
                        Arithmetic::Divide => 3,
                        Arithmetic::Remainder => 13,
                    };
                    Owned::Scalar(
                        e.ty,
                        types::operation(op, e.ty, a.scalar()?, b.scalar()?, Value::default())?,
                    )
                }
            }
            Kind::Compare(op, left, right) => {
                let a = expression(program, left, frame).await?;
                let b = expression(program, right, frame).await?;
                if matches!(left.ty, Type::Optional(_))
                    && matches!(op, Comparison::Equal | Comparison::NotEqual)
                {
                    let same = match (&a, &b) {
                        (Owned::Optional(_, None), Owned::Optional(_, None)) => true,
                        (Owned::Optional(inner, Some(a)), Owned::Optional(_, Some(b))) => {
                            if inner.wide_optional_value() {
                                Arc::ptr_eq(a, b)
                            } else {
                                a.scalar()? == b.scalar()?
                            }
                        }
                        _ => false,
                    };
                    Owned::boolean(if *op == Comparison::Equal {
                        same
                    } else {
                        !same
                    })
                } else if let (Owned::String(a), Owned::String(b)) = (&a, &b) {
                    Owned::boolean(match op {
                        Comparison::Equal => a == b,
                        Comparison::NotEqual => a != b,
                        Comparison::Less => a < b,
                        Comparison::LessEqual => a <= b,
                        Comparison::Greater => a > b,
                        Comparison::GreaterEqual => a >= b,
                    })
                } else {
                    let op = match op {
                        Comparison::Equal => 7,
                        Comparison::NotEqual => 8,
                        Comparison::Less => 9,
                        Comparison::LessEqual => 10,
                        Comparison::Greater => 11,
                        Comparison::GreaterEqual => 12,
                    };
                    Owned::Scalar(
                        Type::Bool,
                        types::operation(op, left.ty, a.scalar()?, b.scalar()?, Value::default())?,
                    )
                }
            }
            Kind::Try(body) => match block(program, body, frame).await {
                Ok(_) => Owned::Optional(Type::String, None),
                Err(error) => {
                    let rendered = if error.starts_with("Adamantium ") {
                        error
                    } else {
                        super::RuntimeError {
                            kind: super::RuntimeErrorKind::Recoverable,
                            code: "R003",
                            message: error,
                            line: None,
                        }
                        .to_string()
                    };
                    Owned::Optional(Type::String, Some(Arc::new(Owned::string(rendered))))
                }
            },
            Kind::Address(_) | Kind::Dereference(_) => {
                return Err("EASYNC001: offsets are unavailable in async workers".into());
            }
            Kind::Collection(..) => {
                return Err("hash collection intrinsics are unavailable in async workers".into());
            }
        })
    })
}
fn block<'a>(
    program: &'a Arc<Program>,
    body: &'a [Statement],
    frame: &'a mut Frame,
) -> Work<'a, Control> {
    Box::pin(async move {
        for statement in body {
            // Every statement is a cancellation/fairness checkpoint, including
            // loop bodies without explicit await operations.
            host::yield_now().await;
            let control = match statement {
                Statement::Noop => Control::Next,
                Statement::Assign(slot, value) => {
                    frame.locals[*slot] = expression(program, value, frame).await?.assigned();
                    Control::Next
                }
                Statement::Disconnect(dst, src) => {
                    frame.locals[*dst] = frame.locals[*src].clone();
                    Control::Next
                }
                Statement::Call(value) => {
                    expression(program, value, frame).await?;
                    Control::Next
                }
                Statement::Print(value, newline) => {
                    let evaluated = expression(program, value, frame).await?;
                    let text = if let Owned::Object(id, fields) = &evaluated {
                        let class = &program.classes[*id as usize];
                        let fields = fields.lock().unwrap();
                        let shown = class
                            .fields
                            .iter()
                            .zip(fields.iter())
                            .filter(|(field, _)| field.public)
                            .map(|(field, value)| {
                                value.text().map(|value| format!("{}={value}", field.name))
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        format!("{}({})", class.name, shown.join(", "))
                    } else {
                        evaluated.text()?
                    };
                    use std::io::Write;
                    let mut output = std::io::stdout().lock();
                    if *newline {
                        write!(output, "{text}\r\n")
                    } else {
                        write!(output, "{text}")
                    }
                    .map_err(|e| e.to_string())?;
                    output.flush().map_err(|e| e.to_string())?;
                    Control::Next
                }
                Statement::Message(value, panic, line) => {
                    let text = expression(program, value, frame).await?.text()?;
                    if *panic {
                        return Err(super::RuntimeError {
                            kind: super::RuntimeErrorKind::Panic,
                            code: "P001",
                            message: text,
                            line: Some(*line),
                        }
                        .to_string());
                    }
                    use std::io::Write;
                    writeln!(
                        std::io::stderr().lock(),
                        "Adamantium program warned at line {line}: {text}"
                    )
                    .map_err(|error| error.to_string())?;
                    Control::Next
                }
                Statement::SetField(object, index, value, hook) => {
                    let object = expression(program, object, frame).await?;
                    let value = expression(program, value, frame).await?.assigned();
                    let Owned::Object(_, fields) = &object else {
                        return Err("expected object".into());
                    };
                    *fields
                        .lock()
                        .unwrap()
                        .get_mut(*index)
                        .ok_or("invalid field")? = value;
                    if let Some(hook) = hook {
                        execute(
                            program.clone(),
                            find(program, hook)?,
                            vec![object],
                            frame.depth + 1,
                        )
                        .await?;
                    }
                    Control::Next
                }
                Statement::SetIndex(list, index, value, _) => {
                    let list = expression(program, list, frame).await?;
                    let index = expression(program, index, frame).await?.integer()? as usize;
                    let value = expression(program, value, frame).await?.assigned();
                    let Owned::List(values) = list else {
                        return Err("expected List".into());
                    };
                    *values
                        .lock()
                        .unwrap()
                        .get_mut(index)
                        .ok_or("List index out of bounds")? = value;
                    Control::Next
                }
                Statement::If(condition, yes, no) => {
                    let truth = expression(program, condition, frame).await?.truthy();
                    block(program, if truth { yes } else { no }, frame).await?
                }
                Statement::While(condition, body) | Statement::Until(condition, body) => {
                    let until = matches!(statement, Statement::Until(..));
                    loop {
                        if expression(program, condition, frame).await?.truthy() == until {
                            break;
                        }
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        host::yield_now().await;
                    }
                    Control::Next
                }
                Statement::Loop(body) => {
                    loop {
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        host::yield_now().await;
                    }
                    Control::Next
                }
                Statement::For(slot, start, end, body) => {
                    let start_value = expression(program, start, frame).await?.scalar()?;
                    let end = expression(program, end, frame).await?.scalar()?;
                    frame.locals[*slot] = Owned::Scalar(start.ty, start_value);
                    loop {
                        let current = frame.locals[*slot].scalar()?;
                        if current.integer(start.ty) >= end.integer(start.ty) {
                            break;
                        }
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        let next = types::operation(
                            0,
                            start.ty,
                            current,
                            Value { lo: 1, hi: 0 },
                            Value::default(),
                        )?;
                        frame.locals[*slot] = Owned::Scalar(start.ty, next);
                        host::yield_now().await;
                    }
                    Control::Next
                }
                Statement::ForEach(slot, values, body) => {
                    let Owned::List(values) = expression(program, values, frame).await? else {
                        return Err("expected a List".into());
                    };
                    let length = values.lock().unwrap().len();
                    for index in 0..length {
                        // Retain the evaluated List, like the native saved slot;
                        // local element mutations remain visible on later visits.
                        let value = values
                            .lock()
                            .unwrap()
                            .get(index)
                            .cloned()
                            .ok_or("List index out of bounds")?;
                        frame.locals[*slot] = value.assigned();
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        host::yield_now().await;
                    }
                    Control::Next
                }
                Statement::Clamp(slot, low, high) => {
                    let low = expression(program, low, frame).await?.scalar()?;
                    let high = expression(program, high, frame).await?.scalar()?;
                    let value = frame.locals[*slot].scalar()?;
                    let Owned::Scalar(ty, _) = frame.locals[*slot] else {
                        return Err("expected scalar".into());
                    };
                    frame.locals[*slot] =
                        Owned::Scalar(ty, types::operation(6, ty, value, low, high)?);
                    Control::Next
                }
                Statement::Remove(value, hook) => {
                    let value = expression(program, value, frame).await?;
                    if let Some(hook) = hook {
                        execute(
                            program.clone(),
                            find(program, hook)?,
                            vec![value],
                            frame.depth + 1,
                        )
                        .await?;
                    }
                    Control::Next
                }
                Statement::Match(value, branches, fallback) => {
                    let value = expression(program, value, frame).await?;
                    let mut selected = None;
                    for (pattern, body) in branches {
                        let pattern = expression(program, pattern, frame).await?;
                        let equal = match (&value, &pattern) {
                            (Owned::String(a), Owned::String(b)) => a == b,
                            _ => value.scalar()? == pattern.scalar()?,
                        };
                        if equal {
                            selected = Some(body.as_slice());
                            break;
                        }
                    }
                    if let Some(body) = selected.or(fallback.as_deref()) {
                        block(program, body, frame).await?
                    } else {
                        Control::Next
                    }
                }
                Statement::Return => Control::Return,
                Statement::Break => Control::Break,
                Statement::Continue => Control::Continue,
                Statement::Exit(_) => {
                    return Err("process exit is unavailable in async workers".into());
                }
            };
            if control != Control::Next {
                return Ok(control);
            }
        }
        Ok(Control::Next)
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
