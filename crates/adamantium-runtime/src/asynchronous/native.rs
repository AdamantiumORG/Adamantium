//! Native value transfer and the synchronous main-thread bridge.
use super::{Handle, Outcome, Owned, Program, immediate, immediate_name, intrinsic, runtime};
use adamantium_types::{self as types, Type, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

type Images = Mutex<HashMap<(u64, u64), Arc<Program>>>;
static IMAGES: OnceLock<Images> = OnceLock::new();

/// The caller owns all native roots for the duration of this synchronous copy.
unsafe fn import(value: Value, ty: Type, program: &Arc<Program>, depth: usize) -> Outcome {
    if depth > 256 {
        return Err("cyclic or deeply nested native value cannot be transferred".into());
    }
    Ok(match ty {
        Type::Enum(id)
            if program
                .enum_layouts
                .get(id as usize)
                .is_some_and(|variants| variants.iter().any(|fields| !fields.is_empty())) =>
        {
            let layout = program.enum_layouts[id as usize]
                .get(value.hi as usize)
                .ok_or("invalid enum discriminant")?;
            if value.lo == 0 {
                return Err("invalid enum payload pointer".into());
            }
            let mut fields = Vec::new();
            for (index, ty) in layout.iter().enumerate() {
                fields.push(unsafe {
                    import(
                        *(value.lo as *const Value).add(index),
                        *ty,
                        program,
                        depth + 1,
                    )?
                });
            }
            Owned::Enum(id, value.hi as u32, Arc::new(fields))
        }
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
            let object = super::WorkerObject::new(
                id,
                fields,
                program.clone(),
                false,
                Arc::new(super::CleanupErrors::default()),
            );
            object
                .initialized
                .store(true, std::sync::atomic::Ordering::Release);
            Owned::Object(id, Arc::new(object))
        }
        Type::List(Type::CHAR_ID) => types::with_characters(value, |text| Owned::string(text))?,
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
            Owned::List(Arc::new(super::WorkerList::typed(fields, Some(ty))))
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
        Owned::Enum(id, variant, fields) => {
            let values = fields
                .iter()
                .cloned()
                .map(export)
                .collect::<Result<Vec<_>, _>>()?;
            let pointer = types::managed_object(if values.is_empty() {
                vec![Value::default()].into_boxed_slice()
            } else {
                values.into_boxed_slice()
            }) as u64;
            if types::ownership_scopes_active() {
                unsafe {
                    crate::ad_owned_enum_init(pointer, id, variant);
                }
            }
            Value {
                lo: pointer,
                hi: u64::from(variant),
            }
        }
        Owned::Handle(value) => types::managed_resource(value),
        Owned::Object(id, ref object) => {
            let fields = object
                .lock()
                .unwrap()
                .clone()
                .into_iter()
                .map(export)
                .collect::<Result<Vec<_>, _>>()?;
            let pointer =
                types::managed_object(if fields.is_empty() && types::ownership_scopes_active() {
                    vec![Value::default()].into_boxed_slice()
                } else {
                    fields.into_boxed_slice()
                }) as u64;
            if types::ownership_scopes_active() {
                unsafe {
                    crate::initialize_exported_class(pointer, id);
                }
                object
                    .armed
                    .store(false, std::sync::atomic::Ordering::Release);
            }
            Value { hi: 0, lo: pointer }
        }
        Owned::List(ref fields) if fields.1 == Some(Type::Char) => {
            types::character_list(value.text()?)
        }
        Owned::List(ref fields) => {
            let list = true;
            let fields = fields
                .lock()
                .unwrap()
                .clone()
                .into_iter()
                .map(export)
                .collect::<Result<Vec<_>, _>>()?;
            Value {
                hi: if list { fields.len() as u64 } else { 0 },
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
pub(crate) unsafe fn evaluate(request: &crate::Request) -> Result<Value, String> {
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
    let name = unsafe { crate::raw_utf8_value(request.b)? }.to_string();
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
        let Handle::Channel(handle) = channel.handle()? else {
            return Err("expected channel".into());
        };
        let ty = handle.ty;
        owned.push(channel);
        owned.push(unsafe { import(args[1], ty, &program, 0)? });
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
