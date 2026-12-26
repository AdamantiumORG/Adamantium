//! Native representation of std/collections. All backing arrays are GC-traced.
use crate::{
    Request,
    types::{self, Type, Value},
};
use adamantium_types::collections::{CollectionOperation as Op, hashable, supported_value};

// Must match the private fields of both bundled generic classes.
const FIELD_COUNT: usize = 5;
const INITIAL_CAPACITY: usize = 8;
const EMPTY: u64 = 0;
const LIVE: u64 = 1;
const DELETED: u64 = 2;

#[derive(Clone, Copy)]
struct Table {
    keys: Value,
    values: Value,
    states: Value,
    size: usize,
    used: usize,
}

fn number(value: usize) -> Value {
    Value {
        lo: value as u64,
        hi: 0,
    }
}
fn array(values: Vec<Value>) -> Value {
    let length = values.len();
    Value {
        lo: types::managed_object(values.into_boxed_slice()) as u64,
        hi: length as u64,
    }
}

// SAFETY for the private helpers: arrays/objects originate in managed_object,
// remain rooted for the call, and callers keep indices within allocated bounds.
unsafe fn at(array: Value, index: usize) -> Value {
    unsafe { (array.lo as *const Value).add(index).read() }
}
unsafe fn put(array: Value, index: usize, value: Value) {
    unsafe { (array.lo as *mut Value).add(index).write(value) };
}

impl Table {
    fn new(capacity: usize) -> Self {
        Self {
            keys: array(vec![Value::default(); capacity]),
            values: array(vec![Value::default(); capacity]),
            states: array(vec![Value::default(); capacity]),
            size: 0,
            used: 0,
        }
    }
    unsafe fn load(object: Value) -> Self {
        unsafe {
            Self {
                keys: at(object, 0),
                values: at(object, 1),
                states: at(object, 2),
                size: at(object, 3).lo as usize,
                used: at(object, 4).lo as usize,
            }
        }
    }
    unsafe fn store(self, object: Value) {
        for (i, value) in [
            self.keys,
            self.values,
            self.states,
            number(self.size),
            number(self.used),
        ]
        .into_iter()
        .enumerate()
        {
            unsafe { put(object, i, value) };
        }
    }
    fn capacity(self) -> usize {
        self.keys.hi as usize
    }

    /// Linear probing remembers tombstones without stopping before later keys.
    unsafe fn locate(self, key: Value, ty: Type) -> Result<(usize, bool), String> {
        let hash = unsafe { key_hash(key, ty) }?;
        let mask = self.capacity() - 1;
        let mut deleted = None;
        for distance in 0..self.capacity() {
            let index = (hash as usize).wrapping_add(distance) & mask;
            match unsafe { at(self.states, index) }.lo {
                EMPTY => return Ok((deleted.unwrap_or(index), false)),
                DELETED => {
                    deleted.get_or_insert(index);
                }
                LIVE if unsafe { key_equal(at(self.keys, index), key, ty) }? => {
                    return Ok((index, true));
                }
                _ => (),
            }
        }
        deleted
            .map(|i| (i, false))
            .ok_or_else(|| "invalid full hash table".into())
    }

    unsafe fn resize(self, capacity: usize, key_type: Type) -> Result<Self, String> {
        let mut copy = Self::new(capacity);
        for i in 0..self.capacity() {
            if unsafe { at(self.states, i) }.lo != LIVE {
                continue;
            }
            let key = unsafe { at(self.keys, i) };
            let (slot, _) = unsafe { copy.locate(key, key_type) }?;
            unsafe {
                put(copy.keys, slot, key);
                put(copy.values, slot, at(self.values, i));
                put(copy.states, slot, number(LIVE as usize));
            }
            copy.size += 1;
            copy.used += 1;
        }
        Ok(copy)
    }
}

unsafe fn key_hash(value: Value, ty: Type) -> Result<u64, String> {
    Ok(if ty == Type::List(Type::CHAR_ID) {
        types::with_characters(value, adamantium_stdlib::collections::hash_key)?
    } else {
        adamantium_stdlib::collections::hash_key(&value.lo)
    })
}
unsafe fn key_equal(a: Value, b: Value, ty: Type) -> Result<bool, String> {
    Ok(if ty == Type::List(Type::CHAR_ID) {
        types::operation(7, ty, a, b, Value::default())?.lo != 0
    } else {
        a.lo == b.lo
    })
}

/// List copies, including UTF-8 character lists, have independent mutable storage.
unsafe fn copy_value(value: Value, ty: Type) -> Result<Value, String> {
    match ty {
        Type::List(Type::CHAR_ID) => {
            types::operation(22, ty, value, Value::default(), Value::default())
        }
        Type::List(inner) => {
            let inner = Type::from_id(inner).ok_or("invalid List element type")?;
            let mut values = Vec::with_capacity(value.hi as usize);
            for i in 0..value.hi as usize {
                values.push(unsafe { copy_value(at(value, i), inner) }?);
            }
            Ok(array(values))
        }
        Type::Optional(inner) if value.hi != 0 => {
            let inner = Type::from_id(inner).ok_or("invalid Optional element type")?;
            let unwrapped = if inner.wide_optional_value() {
                unsafe { (value.lo as *const Value).read() }
            } else {
                Value {
                    lo: value.lo,
                    hi: 0,
                }
            };
            types::convert(unsafe { copy_value(unwrapped, inner) }?, inner, ty)
        }
        _ => Ok(value),
    }
}

/// `request.a` references the five fields of a bundled collection class.
/// Its key/value types and operations have been checked before code generation.
pub(super) unsafe fn evaluate(request: &Request, op: Op) -> Result<Value, String> {
    let key_type = Type::from_id(request.ty).ok_or("invalid hash key type")?;
    let value_type = Type::from_id(request.from).ok_or("invalid hash value type")?;
    if !hashable(key_type) || !supported_value(value_type) {
        return Err("unsupported hash collection types".into());
    }
    let object = request.a;
    if object.lo == 0 {
        return Err("invalid hash collection receiver".into());
    }
    if matches!(op, Op::Initialize | Op::Clear) {
        unsafe { Table::new(INITIAL_CAPACITY).store(object) };
        return Ok(Value::default());
    }
    let mut table = unsafe { Table::load(object) };
    if table.capacity() < INITIAL_CAPACITY || !table.capacity().is_power_of_two() {
        return Err("uninitialized hash collection".into());
    }
    match op {
        Op::Clone => {
            let mut copy = Table::new(table.capacity());
            for i in 0..table.capacity() {
                if unsafe { at(table.states, i) }.lo != LIVE {
                    continue;
                }
                unsafe {
                    put(copy.keys, i, copy_value(at(table.keys, i), key_type)?);
                    put(copy.values, i, copy_value(at(table.values, i), value_type)?);
                    put(copy.states, i, number(LIVE as usize));
                }
            }
            // Tombstones must survive because subsequent lookups follow chains.
            for i in 0..table.capacity() {
                if unsafe { at(table.states, i) }.lo == DELETED {
                    unsafe { put(copy.states, i, number(DELETED as usize)) };
                }
            }
            copy.size = table.size;
            copy.used = table.used;
            let output = Value {
                lo: types::managed_object(vec![Value::default(); FIELD_COUNT].into_boxed_slice())
                    as u64,
                hi: 0,
            };
            unsafe { copy.store(output) };
            Ok(output)
        }
        Op::Length => Ok(number(table.size)),
        Op::Keys | Op::Values => {
            let (source, ty) = if op == Op::Keys {
                (table.keys, key_type)
            } else {
                (table.values, value_type)
            };
            let mut values = Vec::with_capacity(table.size);
            for i in 0..table.capacity() {
                if unsafe { at(table.states, i) }.lo == LIVE {
                    values.push(unsafe { copy_value(at(source, i), ty) }?);
                }
            }
            if ty == Type::Char {
                let text = values
                    .into_iter()
                    .map(types::scalar)
                    .collect::<Result<String, _>>()?;
                Ok(types::character_list(text))
            } else {
                Ok(array(values))
            }
        }
        Op::Insert => {
            let (mut slot, found) = unsafe { table.locate(request.b, key_type) }?;
            if !found && table.used + 1 > table.capacity() * 3 / 4 {
                let capacity = if table.size < table.capacity() / 4 {
                    table.capacity()
                } else {
                    table
                        .capacity()
                        .checked_mul(2)
                        .ok_or("hash collection capacity overflow")?
                };
                table = unsafe { table.resize(capacity, key_type) }?;
                slot = unsafe { table.locate(request.b, key_type) }?.0;
            }
            let value = unsafe { copy_value(request.c, value_type) }?;
            if !found {
                if unsafe { at(table.states, slot) }.lo == EMPTY {
                    table.used += 1;
                }
                table.size += 1;
                unsafe { put(table.keys, slot, copy_value(request.b, key_type)?) };
            }
            unsafe {
                put(table.values, slot, value);
                put(table.states, slot, number(LIVE as usize));
                table.store(object);
            }
            Ok(number(usize::from(!found)))
        }
        Op::Get | Op::GetOr | Op::Contains | Op::Remove => {
            let (slot, found) = unsafe { table.locate(request.b, key_type) }?;
            match op {
                Op::Contains => Ok(number(usize::from(found))),
                Op::Remove => {
                    if found {
                        unsafe {
                            put(table.keys, slot, Value::default());
                            put(table.values, slot, Value::default());
                            put(table.states, slot, number(DELETED as usize));
                        }
                        table.size -= 1;
                        unsafe { table.store(object) };
                    }
                    Ok(number(usize::from(found)))
                }
                Op::Get if !found => Ok(Value::default()),
                Op::Get => {
                    let value = unsafe { copy_value(at(table.values, slot), value_type) }?;
                    if value_type.wide_optional_value() {
                        types::convert(value, value_type, Type::Optional(value_type.id()))
                    } else {
                        // Some(None), Some(0), and Some(false) all need a presence tag.
                        Ok(Value {
                            lo: value.lo,
                            hi: 1,
                        })
                    }
                }
                Op::GetOr => unsafe {
                    copy_value(
                        if found {
                            at(table.values, slot)
                        } else {
                            request.c
                        },
                        value_type,
                    )
                },
                _ => unreachable!(),
            }
        }
        Op::Initialize | Op::Clear => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object() -> Value {
        Value {
            lo: types::managed_object(vec![Value::default(); FIELD_COUNT].into_boxed_slice())
                as u64,
            hi: 0,
        }
    }
    fn request(object: Value, key: u64, value: u64) -> Request {
        Request {
            a: object,
            b: number(key as usize),
            c: number(value as usize),
            output: Value::default(),
            operation: 0,
            ty: Type::U64.id(),
            from: Type::U64.id(),
            reserved: 0,
        }
    }
    fn call(object: Value, op: Op, key: u64, value: u64) -> Value {
        unsafe { evaluate(&request(object, key, value), op) }.unwrap()
    }

    #[test]
    fn collisions_tombstones_reinsertion_and_clone_preserve_probe_chains() {
        let map = object();
        call(map, Op::Initialize, 0, 0);
        let keys = (0..1000)
            .filter(|key| unsafe { key_hash(number(*key), Type::U64) }.unwrap() & 7 == 0)
            .take(4)
            .map(|key| key as u64)
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), 4);
        for (i, key) in keys.iter().enumerate() {
            assert_eq!(call(map, Op::Insert, *key, i as u64).lo, 1);
        }
        assert_eq!(call(map, Op::Remove, keys[0], 0).lo, 1);
        let copy = call(map, Op::Clone, 0, 0);
        for key in keys.iter().skip(1) {
            assert_eq!(call(copy, Op::Contains, *key, 0).lo, 1);
        }
        assert_eq!(call(copy, Op::Insert, keys[0], 99).lo, 1);
        assert_eq!(call(map, Op::Contains, keys[0], 0).lo, 0);
        assert_eq!(call(map, Op::Insert, keys[1], 99).lo, 0);
        assert_eq!(call(map, Op::Length, 0, 0).lo, 3);
        assert_eq!(call(copy, Op::GetOr, keys[1], 123).lo, 1);
    }

    #[test]
    fn growth_deletion_and_clear_match_a_reference_hash_map() {
        let map = object();
        call(map, Op::Initialize, 0, 0);
        let mut reference = std::collections::HashMap::new();
        let mut random = 7u64;
        for i in 0..8000 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let key = (random >> 32) % 500;
            if i % 4 == 0 {
                assert_eq!(
                    call(map, Op::Remove, key, 0).lo,
                    u64::from(reference.remove(&key).is_some())
                );
            } else {
                assert_eq!(
                    call(map, Op::Insert, key, i).lo,
                    u64::from(reference.insert(key, i).is_none())
                );
            }
            assert_eq!(call(map, Op::Length, 0, 0).lo, reference.len() as u64);
            assert_eq!(
                call(map, Op::GetOr, key, u64::MAX).lo,
                *reference.get(&key).unwrap_or(&u64::MAX)
            );
        }
        for (key, value) in reference {
            assert_eq!(call(map, Op::Get, key, 0), Value { lo: value, hi: 1 });
        }
        call(map, Op::Clear, 0, 0);
        assert_eq!(call(map, Op::Length, 0, 0).lo, 0);
        assert_eq!(call(map, Op::Get, 123, 0), Value::default());
        assert_eq!(call(map, Op::Insert, 123, 0).lo, 1);
        assert_eq!(call(map, Op::Get, 123, 0), Value { lo: 0, hi: 1 });
    }
}
