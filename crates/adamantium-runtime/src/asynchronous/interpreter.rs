//! Cooperative evaluation of typed IR inside isolated workers.
use super::{CleanupErrors, Owned, Program, WorkerList, WorkerObject, find, intrinsic};
use adamantium_ir::typed::{
    self, ArithmeticOperator as Arithmetic, ComparisonOperator as Comparison, LogicalOperator,
    ValueTest,
};
use adamantium_stdlib::asynchronous as host;
use adamantium_types::{self as types, Type, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Expression = typed::Expression<Type, Value>;
type Kind = typed::ExpressionKind<Type, Value>;
type Statement = typed::Statement<Type, Value>;
type Work<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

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
    errors: Arc<CleanupErrors>,
}
impl Frame {
    fn store(&mut self, slot: usize, mut value: Owned) {
        value.bind_cleanup(&self.errors);
        let mut old = std::mem::replace(&mut self.locals[slot], value);
        old.bind_cleanup(&self.errors);
        drop(old);
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        while let Some(mut value) = self.locals.pop() {
            value.bind_cleanup(&self.errors);
            drop(value);
        }
    }
}
pub(super) fn execute(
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
            errors: Arc::new(CleanupErrors::default()),
        };
        for (slot, mut value) in args.into_iter().enumerate() {
            value.bind_cleanup(&frame.errors);
            frame.locals[slot] = value;
        }
        let outcome = block(&program, &function.instructions, &mut frame).await;
        let value = function
            .result
            .map_or_else(Owned::none, |slot| frame.locals[slot].clone());
        let errors = frame.errors.clone();
        drop(frame);
        let mut errors = errors.lock().unwrap_or_else(|e| e.into_inner());
        match (outcome, errors.is_empty()) {
            (Ok(_), true) => Ok(value),
            (Ok(_), false) => Err(errors.drain(..).collect::<Vec<_>>().join("; cleanup: ")),
            (Err(error), _) => Err(std::iter::once(error)
                .chain(errors.drain(..))
                .collect::<Vec<_>>()
                .join("; cleanup: ")),
        }
    })
}
fn request_removal(object: &Arc<WorkerObject>) -> bool {
    // One binding/container and the evaluated receiver are expected. Additional
    // Arc owners or containment defer explicit dispatch to the final owner.
    Arc::strong_count(object) <= 2
        && !object.contained.load(std::sync::atomic::Ordering::Acquire)
        && object
            .armed
            .swap(false, std::sync::atomic::Ordering::AcqRel)
}
fn materialize(expression: &Expression, value: Owned) -> Owned {
    if matches!(
        expression.kind,
        Kind::Construct(..)
            | Kind::EnumConstruct(..)
            | Kind::List(..)
            | Kind::Block(..)
            | Kind::Switch(..)
            | Kind::Call(..)
            | Kind::MethodCall(..)
    ) {
        value
    } else {
        value.assigned()
    }
}
fn expression<'a>(
    program: &'a Arc<Program>,
    e: &'a Expression,
    frame: &'a mut Frame,
) -> Work<'a, Owned> {
    Box::pin(async move {
        let mut value = match &e.kind {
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
                    values.push(materialize(arg, expression(program, arg, frame).await?));
                }
                if CLEANING.get() && name.starts_with("$async.") {
                    return Err("async operations cannot suspend or spawn during removal".into());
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
                let receiver = expression(program, object, frame).await?;
                if let Owned::Object(id, fields) = &receiver
                    && program.classes[*id as usize].remove_hook.as_deref() == Some(name)
                {
                    if request_removal(fields) {
                        cleanup(program.clone(), name, receiver)?;
                    }
                    return Ok(Owned::none());
                }
                let mut values = vec![receiver];
                for arg in args {
                    values.push(materialize(arg, expression(program, arg, frame).await?));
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
                    values.push(materialize(field, expression(program, field, frame).await?));
                }
                let object = Owned::Object(
                    *id,
                    Arc::new(WorkerObject::new(
                        *id,
                        values,
                        program.clone(),
                        false,
                        frame.errors.clone(),
                    )),
                );
                if let Some(constructor) = constructor {
                    execute(
                        program.clone(),
                        find(program, constructor)?,
                        vec![object.clone()],
                        frame.depth + 1,
                    )
                    .await?;
                }
                if let Owned::Object(_, object) = &object {
                    object
                        .initialized
                        .store(true, std::sync::atomic::Ordering::Release);
                    object
                        .armed
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                object
            }
            Kind::EnumConstruct(id, variant, fields) => {
                let mut values = Vec::new();
                for field in fields {
                    values.push(materialize(field, expression(program, field, frame).await?));
                }
                for value in &values {
                    value.mark_contained();
                }
                Owned::Enum(*id, *variant, Arc::new(values))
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
            Kind::EnumField(object, variant, index) => {
                let object = expression(program, object, frame).await?;
                let Owned::Enum(_, actual, fields) = object else {
                    return Err("invalid enum payload".into());
                };
                if actual != *variant {
                    return Err(format!(
                        "enum payload requires variant {variant}, found {actual}"
                    ));
                }
                fields
                    .get(*index)
                    .cloned()
                    .ok_or("invalid enum payload field")?
            }
            Kind::EnumTag(object) => {
                let object = expression(program, object, frame).await?;
                let Owned::Enum(_, variant, _) = object else {
                    return Err("invalid enum value".into());
                };
                Owned::number(u64::from(variant))
            }
            Kind::List(values) => {
                let mut out = Vec::new();
                for v in values {
                    out.push(materialize(v, expression(program, v, frame).await?));
                }
                Owned::List(Arc::new(WorkerList::typed(
                    out,
                    if let Type::List(inner) = e.ty {
                        Type::from_id(inner)
                    } else {
                        None
                    },
                )))
            }
            Kind::ListLength(value, op, _) => {
                use unicode_segmentation::UnicodeSegmentation;
                let value = expression(program, value, frame).await?;
                Owned::number(match op {
                    14 | 16 => {
                        let Owned::List(values) = value else {
                            return Err("expected List".into());
                        };
                        let values = values.lock().unwrap();
                        if *op == 14 {
                            values.len()
                        } else {
                            values.iter().try_fold(0usize, |length, value| {
                                Ok::<_, String>(length + types::scalar(value.scalar()?)?.len_utf8())
                            })?
                        }
                    }
                    17 => value.text()?.graphemes(true).count(),
                    _ => return Err("invalid length operation".into()),
                } as u64)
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
                if let (Owned::List(a), Owned::List(b)) = (&a, &b) {
                    let mut joined = a.lock().unwrap().clone();
                    joined.extend(b.lock().unwrap().iter().cloned());
                    Owned::List(Arc::new(WorkerList::typed(joined, a.1)))
                } else {
                    let op = match op {
                        Arithmetic::Add => 0,
                        Arithmetic::Subtract => 1,
                        Arithmetic::Multiply => 2,
                        Arithmetic::Divide => 3,
                        Arithmetic::Remainder => 13,
                        Arithmetic::Power => 23,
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
                    let same = a.equal(&b)?;
                    Owned::boolean(if *op == Comparison::Equal {
                        same
                    } else {
                        !same
                    })
                } else if matches!(left.ty, Type::List(_)) {
                    if matches!(op, Comparison::Equal | Comparison::NotEqual) {
                        let equal = a.equal(&b)?;
                        Owned::boolean(if *op == Comparison::Equal {
                            equal
                        } else {
                            !equal
                        })
                    } else {
                        let a = a.text()?;
                        let b = b.text()?;
                        Owned::boolean(match op {
                            Comparison::Equal => a == b,
                            Comparison::NotEqual => a != b,
                            Comparison::Less => a < b,
                            Comparison::LessEqual => a <= b,
                            Comparison::Greater => a > b,
                            Comparison::GreaterEqual => a >= b,
                        })
                    }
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
                Ok(_) => Owned::Optional(Type::List(Type::CHAR_ID), None),
                Err(error) => {
                    let rendered = if error.starts_with("Adamantium ") {
                        error
                    } else {
                        crate::RuntimeError {
                            kind: crate::RuntimeErrorKind::Recoverable,
                            code: "R003",
                            message: error,
                            line: None,
                        }
                        .to_string()
                    };
                    Owned::Optional(
                        Type::List(Type::CHAR_ID),
                        Some(Arc::new(Owned::string(rendered))),
                    )
                }
            },
            Kind::Switch(subject, slot, arms, fallback) => {
                let value = expression(program, subject, frame).await?;
                frame.store(*slot, materialize(subject, value));
                let mut selected = None;
                for (condition, bindings, guard, result) in arms {
                    if expression(program, condition, frame).await?.truthy() {
                        block(program, bindings, frame).await?;
                        if match guard {
                            Some(guard) => expression(program, guard, frame).await?.truthy(),
                            None => true,
                        } {
                            selected = Some(result);
                            break;
                        }
                    }
                }
                match selected.or(fallback.as_deref()) {
                    Some(result) => expression(program, result, frame).await?,
                    None => return Err("non-exhaustive switch expression".into()),
                }
            }
            Kind::Block(statements, result, locals) => {
                block(program, statements, frame).await?;
                let value = expression(program, result, frame).await?;
                if let Kind::Variable(slot) = result.kind
                    && locals.contains(&slot)
                {
                    frame.store(slot, Owned::none());
                }
                value
            }
            Kind::Address(_) | Kind::Dereference(_) => {
                return Err("EASYNC001: offsets are unavailable in async workers".into());
            }
            Kind::Collection(..) => {
                return Err("hash collection intrinsics are unavailable in async workers".into());
            }
        };
        value.bind_cleanup(&frame.errors);
        Ok(value)
    })
}
fn cleanup_errors(frame: &Frame) -> Option<String> {
    let mut errors = frame.errors.lock().unwrap_or_else(|e| e.into_inner());
    if errors.is_empty() {
        None
    } else {
        Some(errors.drain(..).collect::<Vec<_>>().join("; cleanup: "))
    }
}
fn block<'a>(
    program: &'a Arc<Program>,
    body: &'a [Statement],
    frame: &'a mut Frame,
) -> Work<'a, Control> {
    Box::pin(async move {
        let start = body
            .iter()
            .rposition(|s| !matches!(s, Statement::Release(_)))
            .map_or(0, |i| i + 1);
        let result = block_body(program, &body[..start], frame).await;
        // Region Release suffixes are a finally edge, not cancellation points.
        for statement in &body[start..] {
            if let Statement::Release(slot) = statement {
                frame.store(*slot, Owned::none());
            }
        }
        match (result, cleanup_errors(frame)) {
            (Ok(control), None) => Ok(control),
            (Ok(_), Some(error)) => Err(error),
            (Err(error), None) => Err(error),
            (Err(error), Some(cleanup)) => Err(format!("{error}; cleanup: {cleanup}")),
        }
    })
}
fn block_body<'a>(
    program: &'a Arc<Program>,
    body: &'a [Statement],
    frame: &'a mut Frame,
) -> Work<'a, Control> {
    Box::pin(async move {
        for statement in body {
            // Every statement is a cancellation/fairness checkpoint, including
            // loop bodies without explicit await operations.
            if !CLEANING.get() {
                host::yield_now().await;
            }
            let control = match statement {
                Statement::Noop => Control::Next,
                Statement::Assign(slot, value) => {
                    let value = materialize(value, expression(program, value, frame).await?);
                    frame.store(*slot, value);
                    Control::Next
                }
                Statement::Disconnect(dst, src) => {
                    frame.store(*dst, frame.locals[*src].clone());
                    Control::Next
                }
                Statement::Move(dst, src) => {
                    let value = std::mem::replace(&mut frame.locals[*src], Owned::none());
                    frame.store(*dst, value);
                    Control::Next
                }
                Statement::Release(slot) => {
                    frame.store(*slot, Owned::none());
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
                        return Err(crate::RuntimeError {
                            kind: crate::RuntimeErrorKind::Panic,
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
                    let value = materialize(value, expression(program, value, frame).await?);
                    let Owned::Object(_, fields) = &object else {
                        return Err("expected object".into());
                    };
                    value.mark_contained();
                    let mut old = {
                        let mut fields = fields.lock().unwrap();
                        std::mem::replace(fields.get_mut(*index).ok_or("invalid field")?, value)
                    };
                    old.bind_cleanup(&frame.errors);
                    drop(old);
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
                    let value = materialize(value, expression(program, value, frame).await?);
                    let Owned::List(values) = list else {
                        return Err("expected List".into());
                    };
                    value.mark_contained();
                    let mut old = {
                        let mut values = values.lock().unwrap();
                        std::mem::replace(
                            values.get_mut(index).ok_or("List index out of bounds")?,
                            value,
                        )
                    };
                    old.bind_cleanup(&frame.errors);
                    drop(old);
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
                        if !CLEANING.get() {
                            host::yield_now().await;
                        }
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
                        if !CLEANING.get() {
                            host::yield_now().await;
                        }
                    }
                    Control::Next
                }
                Statement::For(slot, start, end, body, endpoint) => {
                    let start_value = expression(program, start, frame).await?.scalar()?;
                    let end = expression(program, end, frame).await?.scalar()?;
                    frame.locals[*slot] = Owned::Scalar(start.ty, start_value);
                    loop {
                        let current = frame.locals[*slot].scalar()?;
                        let inclusive = *endpoint == adamantium_ir::typed::RangeEnd::Inclusive;
                        if current.integer(start.ty) > end.integer(start.ty)
                            || (!inclusive && current.integer(start.ty) == end.integer(start.ty))
                        {
                            break;
                        }
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        // Exclusive async ranges retain their pre-body induction snapshot.
                        let current = if inclusive {
                            frame.locals[*slot].scalar()?
                        } else {
                            current
                        };
                        if inclusive && current.integer(start.ty) >= end.integer(start.ty) {
                            break;
                        }
                        let next = types::operation(
                            0,
                            start.ty,
                            current,
                            Value { lo: 1, hi: 0 },
                            Value::default(),
                        )?;
                        frame.locals[*slot] = Owned::Scalar(start.ty, next);
                        if !CLEANING.get() {
                            host::yield_now().await;
                        }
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
                        frame.store(*slot, value.assigned());
                        match block(program, body, frame).await? {
                            Control::Break => break,
                            Control::Return => return Ok(Control::Return),
                            _ => {}
                        }
                        if !CLEANING.get() {
                            host::yield_now().await;
                        }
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
                        if let Owned::Object(id, _) = &value
                            && program.classes[*id as usize].remove_hook.is_none()
                        {
                            execute(
                                program.clone(),
                                find(program, hook)?,
                                vec![value],
                                frame.depth + 1,
                            )
                            .await?;
                        } else if let Owned::Object(_, object) = &value {
                            if request_removal(object) {
                                cleanup(program.clone(), hook, value)?;
                            }
                        } else {
                            return Err("expected object for removal".into());
                        }
                    }
                    Control::Next
                }
                Statement::Match(value, branches, fallback) => {
                    let value = expression(program, value, frame).await?;
                    let mut selected = None;
                    for (pattern, body) in branches {
                        let pattern = expression(program, pattern, frame).await?;
                        let equal = value.equal(&pattern)?;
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
            if let Some(error) = cleanup_errors(frame) {
                return Err(error);
            }
            if control != Control::Next {
                return Ok(control);
            }
        }
        Ok(Control::Next)
    })
}

thread_local! { static CLEANING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// A cleanup poll never yields: cancellation is observed only after Drop returns.
/// An unsupported suspending operation becomes a cleanup error, never a wait.
pub(super) fn cleanup(program: Arc<Program>, hook: &str, receiver: Owned) -> Result<(), String> {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            CLEANING.set(self.0);
        }
    }
    let _reset = Reset(CLEANING.replace(true));
    let index = find(&program, hook)?;
    let mut work = execute(program, index, vec![receiver], 0);
    match work
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        std::task::Poll::Ready(result) => result.map(|_| ()),
        std::task::Poll::Pending => Err("removal attempted to suspend during cleanup".into()),
    }
}
