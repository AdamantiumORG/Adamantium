//! Type rules for the native async intrinsics. No source heap pointer is Send.
use super::{Checker, Expression, Kind};
use crate::syntax;
use crate::types::Type;

impl Checker<'_> {
    pub(super) fn async_expression(
        &mut self,
        call: &syntax::Call,
        expected: Option<Type>,
    ) -> Result<Expression, String> {
        let operation = call.name.strip_prefix("$async_").unwrap();
        let count = call.arguments.len();
        let arity = match operation {
            "current_worker" | "current_task" | "yield" => (0, 0),
            "channel" | "shutdown" => (0, 1),
            "send" => (2, 2),
            "spawn" | "await" | "cancel" | "is_finished" | "state" | "error" | "sleep"
            | "configure" | "spawn_class" | "receive" | "close" | "join" | "spawn_many"
            | "unwrap" => (1, 1),
            _ => {
                return Err(call
                    .position
                    .error(format!("unknown std/async operation '{operation}'")));
            }
        };
        if count < arity.0 || count > arity.1 {
            return Err(call.position.error(format!(
                "async.{operation} expects {}..={} arguments, found {count}",
                arity.0, arity.1
            )));
        }
        let mut arguments = Vec::new();
        for (index, argument) in call.arguments.iter().enumerate() {
            let expected = if matches!(operation, "sleep" | "configure" | "channel") {
                Some(Type::U64)
            } else if operation == "send" && index == 1 {
                match arguments.first().map(|a: &Expression| a.ty) {
                    Some(Type::Channel(inner)) => Type::from_id(inner),
                    _ => None,
                }
            } else {
                None
            };
            if operation == "send" && index == 1 {
                let value = self.expression(argument, None)?;
                self.ensure_transferable(value.ty)
                    .map_err(|error| call.position.error(error))?;
                arguments.push(if let Some(expected) = expected {
                    self.convert(value, expected)?
                } else {
                    value
                });
            } else {
                arguments.push(self.expression(argument, expected)?);
            }
        }
        let first = arguments.first().map(|a| a.ty);
        if operation == "unwrap" {
            let Some(Type::Optional(inner)) = first else {
                return Err(call
                    .position
                    .error("async.unwrap requires an Optional value"));
            };
            return Ok(Expression {
                ty: Type::from_id(inner).ok_or("invalid Optional type")?,
                kind: Kind::Unwrap(Box::new(arguments.remove(0)), call.position.line()),
            });
        }
        let mut name = format!("$async.{operation}");
        let ty = match operation {
            "current_worker" | "current_task" => Type::U64,
            "sleep" | "yield" | "configure" | "close" | "send" | "shutdown" => {
                if matches!(operation, "send" | "close") && !matches!(first, Some(Type::Channel(_)))
                {
                    return Err(call.position.error("expected a Channel handle"));
                }
                if operation == "shutdown" && count == 1 && !matches!(first, Some(Type::Actor(_))) {
                    return Err(call
                        .position
                        .error("shutdown expects an Actor handle or no arguments"));
                }
                Type::None
            }
            "channel" => {
                let inner = match expected {
                    Some(Type::Channel(inner)) => inner,
                    _ => Type::I32.id(),
                };
                let ty = Type::from_id(inner).ok_or("invalid Channel type")?;
                self.ensure_transferable(ty)
                    .map_err(|e| call.position.error(e))?;
                name = format!("$async.channel.{inner}");
                Type::Channel(inner)
            }
            "spawn" | "await" | "cancel" | "is_finished" | "state" | "error" => {
                let inner =
                    match first {
                        Some(Type::Task(inner)) => inner,
                        Some(Type::Actor(_)) if !matches!(operation, "spawn" | "await") => {
                            Type::None.id()
                        }
                        _ => return Err(call.position.error(format!(
                            "async.{operation} requires a Task; call an #[asyncfun] function first"
                        ))),
                    };
                match operation {
                    "spawn" => Type::Task(inner),
                    "await" => Type::from_id(inner).ok_or("invalid Task result")?,
                    "cancel" => Type::None,
                    "is_finished" => Type::Bool,
                    "state" => Type::String,
                    _ => Type::Optional(Type::String.id()),
                }
            }
            "spawn_class" => {
                let Some(Type::Class(id)) = first else {
                    return Err(call
                        .position
                        .error("spawn_class requires an asyncclass instance"));
                };
                if !self.classes[id as usize].async_class {
                    return Err(call.position.error("spawn_class requires #[asyncclass]"));
                }
                self.ensure_transferable(Type::Class(id))
                    .map_err(|e| call.position.error(e))?;
                name = format!("$async.spawn_class.{id}");
                Type::Actor(id)
            }
            "receive" => {
                let Some(Type::Channel(inner)) = first else {
                    return Err(call.position.error("receive requires a Channel handle"));
                };
                Type::Optional(inner)
            }
            "join" | "spawn_many" => {
                let Some(Type::List(inner)) = first else {
                    return Err(call.position.error("expected a List of Task handles"));
                };
                let Some(Type::Task(value)) = Type::from_id(inner) else {
                    return Err(call.position.error("expected a List of Task handles"));
                };
                if operation == "join" {
                    Type::List(value)
                } else {
                    Type::List(inner)
                }
            }
            _ => unreachable!(),
        };
        Ok(Expression {
            ty,
            kind: Kind::Call(name, arguments),
        })
    }

    pub(super) fn ensure_transferable(&self, ty: Type) -> Result<(), String> {
        transferable(self.classes, ty, &mut Vec::new())
    }
}

fn transferable(
    classes: &[syntax::ClassDefinition],
    ty: Type,
    path: &mut Vec<u32>,
) -> Result<(), String> {
    match ty {
        Type::Offset(_)=>Err("EASYNC001: an offset cannot cross an async boundary; pass an owned value or use a channel".into()),
        Type::Optional(inner)|Type::List(inner)=>transferable(classes,Type::from_id(inner).ok_or("invalid transferable type")?,path),
        Type::Class(id)=> {
            let class=&classes[id as usize];
            if adamantium_types::collections::collection_types(&class.name,class.fields.iter().map(|field|field.ty)).is_some() {
                return Err("EASYNC002: hash collections cannot enter isolated workers yet; send a List of owned values instead".into());
            }
            if path.contains(&id) {return Err("EASYNC001: recursive class graphs are unsupported in workers; send an immutable value or an actor handle".into());}
            path.push(id);
            for field in &classes[id as usize].fields {transferable(classes,field.ty,path)?;}
            path.pop();Ok(())
        },
        _=>Ok(()),
    }
}

/// Check the transitive callable graph before code generation. Ordinary helpers
/// reached from a worker obey the same restrictions as annotated functions.
pub(super) fn validate_workers(
    source: &syntax::Program,
    functions: &[super::Function],
    location: &std::cell::Cell<Option<super::TypeErrorLocation>>,
) -> Result<(), String> {
    use super::Instruction as S;
    fn expr(e: &Expression, calls: &mut Vec<String>) -> Result<(), String> {
        match &e.kind {
            Kind::Address(_) | Kind::Dereference(_) => return Err(
                "EASYNC001: worker code cannot access offsets; use owned values or message passing"
                    .into(),
            ),
            Kind::Collection(..) => return Err(
                "EASYNC002: hash collection intrinsics are not supported in isolated worker code"
                    .into(),
            ),
            Kind::Call(name, args) => {
                if adamantium_types::random::decode(name).is_some() {
                    return Err(
                        "random functions are currently unavailable in async workers".into(),
                    );
                }
                if name == "$input" {
                    return Err("EASYNC002: console input blocks a worker; read input in main and send the value".into());
                }
                if name == "$async.shutdown" && args.is_empty() {
                    return Err("EASYNC002: global runtime shutdown must run in main".into());
                }
                if !name.starts_with("$async.") {
                    calls.push(name.clone());
                }
                for arg in args {
                    expr(arg, calls)?;
                }
            }
            Kind::MethodCall(name, object, args) => {
                calls.push(name.clone());
                expr(object, calls)?;
                for arg in args {
                    expr(arg, calls)?;
                }
            }
            Kind::Construct(_, args, name) => {
                calls.push(name.clone());
                for arg in args {
                    expr(arg, calls)?;
                }
            }
            Kind::Negate(v)
            | Kind::Not(v)
            | Kind::Convert(v)
            | Kind::Unwrap(v, _)
            | Kind::StringLength(v, _)
            | Kind::Field(v, _)
            | Kind::Test(_, v) => expr(v, calls)?,
            Kind::Binary(_, a, b)
            | Kind::Compare(_, a, b)
            | Kind::Logical(_, a, b)
            | Kind::Index(a, b, _) => {
                expr(a, calls)?;
                expr(b, calls)?;
            }
            Kind::List(values) => {
                for value in values {
                    expr(value, calls)?;
                }
            }
            Kind::Try(body) => block(body, calls)?,
            Kind::Variable(_) | Kind::Constant(_) | Kind::String(_) => {}
        }
        Ok(())
    }
    fn block(body: &[S], calls: &mut Vec<String>) -> Result<(), String> {
        for statement in body {
            match statement {
                S::Exit(_)=>return Err("EASYNC002: a worker cannot terminate the process; return a result or send a shutdown message".into()),
                S::Assign(_,v)|S::Print(v,_)|S::Call(v)|S::Message(v,_,_)=>expr(v,calls)?,
                S::Remove(v,hook)=>{expr(v,calls)?;if let Some(hook)=hook{calls.push(hook.clone());}},
                S::SetField(a,_,b,hook)=>{expr(a,calls)?;expr(b,calls)?;if let Some(hook)=hook{calls.push(hook.clone());}},
                S::SetIndex(a,b,c,_)=>{expr(a,calls)?;expr(b,calls)?;expr(c,calls)?;},
                S::Clamp(_,a,b)=>{expr(a,calls)?;expr(b,calls)?;},
                S::If(v,a,b)=>{expr(v,calls)?;block(a,calls)?;block(b,calls)?;},
                S::While(v,body)|S::Until(v,body)|S::ForEach(_,v,body)=>{expr(v,calls)?;block(body,calls)?;},
                S::Loop(body)=>block(body,calls)?,
                S::For(_,a,b,body)=>{expr(a,calls)?;expr(b,calls)?;block(body,calls)?;},
                S::Match(v,branches,fallback)=>{expr(v,calls)?;for (pattern,body) in branches {expr(pattern,calls)?;block(body,calls)?;}if let Some(body)=fallback {block(body,calls)?;}},
                S::Noop|S::Disconnect(..)|S::Break|S::Continue|S::Return=>{},
            }
        }
        Ok(())
    }
    let mut pending = source
        .functions
        .iter()
        .filter(|f| {
            matches!(
                f.async_kind,
                syntax::AsyncKind::Function | syntax::AsyncKind::Listener
            )
        })
        .map(|f| f.name.clone())
        .collect::<Vec<_>>();
    let mut seen = std::collections::HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some((index, function)) = functions.iter().enumerate().find(|(_, f)| f.name == name)
        else {
            return Err(format!(
                "EASYNC002: package call '{name}' is not supported in worker code"
            ));
        };
        let parsed = &source.functions[index];
        for (index, ty) in function.types.iter().enumerate() {
            if let Err(error) = transferable(&source.classes, *ty, &mut Vec::new()) {
                let position = parsed
                    .bindings
                    .get(index)
                    .map_or(parsed.position, |(_, position)| *position);
                location.set(Some(super::TypeErrorLocation::Statement(position)));
                return Err(position.error(error));
            }
        }
        for (index, instruction) in function.instructions.iter().enumerate() {
            let calls_before = pending.len();
            if let Err(error) = block(std::slice::from_ref(instruction), &mut pending) {
                let position = parsed
                    .positions
                    .get(index)
                    .copied()
                    .unwrap_or(parsed.position);
                location.set(Some(super::TypeErrorLocation::Statement(position)));
                return Err(position.error(error));
            }
            if pending[calls_before..].iter().any(|name| {
                source
                    .functions
                    .iter()
                    .any(|f| f.name == *name && f.async_kind == syntax::AsyncKind::HostOnly)
            }) {
                let position = parsed
                    .positions
                    .get(index)
                    .copied()
                    .unwrap_or(parsed.position);
                location.set(Some(super::TypeErrorLocation::Statement(position)));
                return Err(position.error("EASYNC002: package calls are unavailable in workers; call the package in main and send its result"));
            }
        }
    }
    Ok(())
}
