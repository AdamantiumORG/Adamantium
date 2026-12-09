//! Cooperative evaluation of typed IR inside isolated workers.
use super::{Owned, Program, find, intrinsic};
use adamantium_ir::typed::{
    self, ArithmeticOperator as Arithmetic, ComparisonOperator as Comparison, LogicalOperator,
    ValueTest,
};
use adamantium_stdlib::asynchronous as host;
use adamantium_types::{self as types, Type, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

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
                        crate::RuntimeError {
                            kind: crate::RuntimeErrorKind::Recoverable,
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
