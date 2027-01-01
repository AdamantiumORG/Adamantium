pub mod collections;

use rustc_apfloat::{
    Float, FloatConvert, Round, Status,
    ieee::{Double, Quad, Single},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TypeId(pub u32);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum TypeKind {
    Primitive(Type),
    Optional(TypeId),
    List(TypeId),
    Offset(TypeId),
}

#[derive(Clone, Debug, Default)]
pub struct TypeInterner {
    kinds: Vec<TypeKind>,
    ids: HashMap<TypeKind, TypeId>,
}

impl TypeInterner {
    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(id) = self.ids.get(&kind) {
            return *id;
        }
        let id = TypeId(u32::try_from(self.kinds.len()).expect("too many canonical types"));
        self.kinds.push(kind.clone());
        self.ids.insert(kind, id);
        id
    }

    pub fn kind(&self, id: TypeId) -> Option<&TypeKind> {
        self.kinds.get(id.0 as usize)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveType {
    Int,
    Float,
    Unsigned,
    Char,
    List(u32),
    None,
}

pub fn infer_literal(text: &str) -> PrimitiveType {
    if text == "None" {
        PrimitiveType::None
    } else if text.starts_with('"') {
        PrimitiveType::List(Type::CHAR_ID)
    } else if text.starts_with('\'') {
        PrimitiveType::Char
    } else if text.contains('.') {
        PrimitiveType::Float
    } else {
        PrimitiveType::Int
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Type {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    F128,
    Char,
    Bool,
    None,
    Enum(u32),
    Class(u32),
    Optional(u32),
    List(u32),
    Offset(u32),
    Task(u32),
    Actor(u32),
    Channel(u32),
}

impl Type {
    pub const CHAR_ID: u32 = 16 << 3;
    pub fn wide_optional_value(self) -> bool {
        matches!(
            self,
            Self::F128 | Self::Class(_) | Self::Enum(_) | Self::List(_) | Self::Optional(_)
        )
    }
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "i8" => Self::I8,
            "i16" => Self::I16,
            "i32" | "int" => Self::I32,
            "i64" => Self::I64,
            "u8" => Self::U8,
            "u16" => Self::U16,
            "u32" | "u" => Self::U32,
            "u64" => Self::U64,
            "f32" => Self::F32,
            "f64" | "float" => Self::F64,
            "f128" => Self::F128,
            "char" => Self::Char,
            "bool" => Self::Bool,
            "None" => Self::None,
            _ => return None,
        })
    }
    pub fn from_id(id: u32) -> Option<Self> {
        let payload = id >> 3;
        match id & 7 {
            1 => return Some(Self::Enum(payload)),
            2 => return Some(Self::Class(payload)),
            3 if Self::from_id(payload).is_some() => return Some(Self::Optional(payload)),
            4 if Self::from_id(payload).is_some() => return Some(Self::List(payload)),
            5 if Self::from_id(payload).is_some() => return Some(Self::Offset(payload)),
            6 => return Self::from_id(payload).map(|_| Self::Task(payload)),
            7 => return Some(Self::Actor(payload)),
            0 => (),
            _ => return None,
        }
        Some(match payload {
            0 => Self::I8,
            1 => Self::I16,
            2 => Self::I32,
            3 => Self::I64,
            // ID 4 belonged to the removed experimental `u4` type.
            5 => Self::U8,
            6 => Self::U16,
            7 => Self::U32,
            8 => Self::U64,
            9 => Self::F32,
            10 => Self::F64,
            11 => Self::F128,
            16 => Self::Char,
            13 => Self::Bool,
            14 => Self::None,
            payload if payload & 15 == 15 => {
                let inner = payload >> 4;
                Self::from_id(inner)?;
                Self::Channel(inner)
            }
            _ => return None,
        })
    }
    pub fn id(self) -> u32 {
        match self {
            Self::I8 => 0 << 3,
            Self::I16 => 1 << 3,
            Self::I32 => 2 << 3,
            Self::I64 => 3 << 3,
            Self::U8 => 5 << 3,
            Self::U16 => 6 << 3,
            Self::U32 => 7 << 3,
            Self::U64 => 8 << 3,
            Self::F32 => 9 << 3,
            Self::F64 => 10 << 3,
            Self::F128 => 11 << 3,
            Self::Char => Self::CHAR_ID,
            Self::Bool => 13 << 3,
            Self::None => 14 << 3,
            Self::Enum(id) => (id << 3) | 1,
            Self::Class(id) => (id << 3) | 2,
            Self::Optional(id) => (id << 3) | 3,
            Self::List(id) => (id << 3) | 4,
            Self::Offset(id) => (id << 3) | 5,
            Self::Task(id) => (id << 3) | 6,
            Self::Actor(id) => (id << 3) | 7,
            Self::Channel(id) => (id << 7) | 120,
        }
    }
    pub fn integer(self) -> bool {
        matches!(
            self,
            Self::I8
                | Self::I16
                | Self::I32
                | Self::I64
                | Self::U8
                | Self::U16
                | Self::U32
                | Self::U64
        )
    }
    pub fn floating(self) -> bool {
        matches!(self, Self::F32 | Self::F64 | Self::F128)
    }
    pub fn numeric(self) -> bool {
        self.integer() || self.floating()
    }
    pub fn unsigned(self) -> bool {
        matches!(self, Self::U8 | Self::U16 | Self::U32 | Self::U64)
    }
    pub fn bounds(self) -> (i128, i128) {
        match self {
            Self::I8 => (i8::MIN as i128, i8::MAX as i128),
            Self::I16 => (i16::MIN as i128, i16::MAX as i128),
            Self::I32 => (i32::MIN as i128, i32::MAX as i128),
            Self::I64 => (i64::MIN as i128, i64::MAX as i128),
            Self::U8 => (0, u8::MAX as i128),
            Self::U16 => (0, u16::MAX as i128),
            Self::U32 => (0, u32::MAX as i128),
            Self::U64 => (0, u64::MAX as i128),
            _ => (0, 0),
        }
    }
}

#[cfg(test)]
mod removed_type_tests {
    use super::Type;

    #[test]
    fn u4_is_not_a_type_and_its_old_id_is_reserved() {
        assert_eq!(Type::parse("u4"), None);
        assert_eq!(Type::from_id(4 << 3), None);
        assert_eq!(Type::U8.id(), 5 << 3);
    }
}
impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::F128 => "f128",
            Self::Char => "char",
            Self::Bool => "bool",
            Self::None => "None",
            Self::Enum(_) => "enum",
            Self::Class(_) => "class",
            Self::Optional(_) => "optional",
            Self::List(inner) => {
                return write!(f, "List[{}]", Self::from_id(*inner).ok_or(std::fmt::Error)?);
            }
            Self::Offset(_) => "offset",
            Self::Task(_) => "Task",
            Self::Actor(_) => "Actor",
            Self::Channel(_) => "Channel",
        })
    }
}

/// Type aliases supplied by the implicit standard prelude.
pub fn prelude_aliases() -> [(&'static str, Type); 2] {
    [
        ("String", Type::List(Type::CHAR_ID)),
        ("string", Type::List(Type::CHAR_ID)),
    ]
}

/// Resolve built-in types and ordinary prelude aliases in boundary schemas.
pub fn prelude_type(name: &str) -> Option<Type> {
    fn resolve(name: &str, depth: usize) -> Option<Type> {
        if depth > 10 {
            return None;
        }
        let name = name.trim();
        if let Some(ty) = Type::parse(name) {
            return Some(ty);
        }
        if let Some((_, ty)) = prelude_aliases()
            .into_iter()
            .find(|(alias, _)| *alias == name)
        {
            return Some(ty);
        }
        for (prefix, optional) in [("List[", false), ("Optional[", true)] {
            if let Some(inner) = name.strip_prefix(prefix).and_then(|s| s.strip_suffix(']')) {
                let inner = resolve(inner, depth + 1)?;
                if inner.id() > u32::MAX >> 3 {
                    return None;
                }
                return Some(if optional {
                    Type::Optional(inner.id())
                } else {
                    Type::List(inner.id())
                });
            }
        }
        None
    }
    resolve(name, 0)
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[repr(C)]
pub struct Value {
    pub lo: u64,
    pub hi: u64,
}
impl Value {
    pub fn bits(self) -> u128 {
        (self.hi as u128) << 64 | self.lo as u128
    }
    pub fn from_bits(bits: u128) -> Self {
        Self {
            lo: bits as u64,
            hi: (bits >> 64) as u64,
        }
    }
    pub fn integer(self, ty: Type) -> i128 {
        if ty.unsigned() {
            self.lo as i128
        } else {
            self.lo as i64 as i128
        }
    }
}

pub fn integer(value: i128, ty: Type) -> Result<Value, String> {
    let (low, high) = ty.bounds();
    if !ty.integer() || value < low || value > high {
        return Err(format!("value {value} is outside the range of {ty}"));
    }
    Ok(Value {
        lo: value as u64,
        hi: 0,
    })
}
fn float_literal<F: Float>(text: &str) -> Result<Value, String> {
    let result = F::from_str_r(text, Round::NearestTiesToEven)
        .map_err(|e| format!("invalid floating-point literal: {e:?}"))?;
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP)
        || !result.value.is_finite()
    {
        return Err("floating-point literal is outside the finite range".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn literal(text: &str, ty: Type) -> Result<Value, String> {
    if ty == Type::Char {
        let mut scalars = text.chars();
        let c = scalars
            .next()
            .filter(|_| scalars.next().is_none())
            .ok_or("char requires exactly one Unicode Scalar Value")?;
        return Ok(Value {
            lo: c as u32 as u64,
            hi: 0,
        });
    }
    if ty.integer() {
        return integer(
            text.parse::<i128>()
                .map_err(|_| format!("invalid integer literal '{text}' for {ty}"))?,
            ty,
        );
    }
    match ty {
        Type::F32 => float_literal::<Single>(text),
        Type::F64 => float_literal::<Double>(text),
        Type::F128 => float_literal::<Quad>(text),
        _ => Err(format!("numeric literal cannot have type {ty}")),
    }
}

fn floating<F: Float>(op: u32, a: Value, b: Value, c: Value) -> Result<Value, String> {
    let (a, b, c) = (
        F::from_bits(a.bits()),
        F::from_bits(b.bits()),
        F::from_bits(c.bits()),
    );
    if (7..=12).contains(&op) {
        let result = match op {
            7 => a == b,
            8 => a != b,
            9 => a < b,
            10 => a <= b,
            11 => a > b,
            12 => a >= b,
            _ => unreachable!(),
        };
        return Ok(Value {
            lo: result as u64,
            hi: 0,
        });
    }
    let result = match op {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => a / b,
        4 => return Ok(Value::from_bits((-a).to_bits())),
        6 => {
            if b > c {
                return Err("invalid clamp range".into());
            }
            return Ok(Value::from_bits(
                if a < b {
                    b
                } else if a > c {
                    c
                } else {
                    a
                }
                .to_bits(),
            ));
        }
        _ => return Err("invalid operation".into()),
    };
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP | Status::DIV_BY_ZERO)
        || !result.value.is_finite()
    {
        return Err("floating-point overflow or division by zero".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn operation(op: u32, ty: Type, a: Value, b: Value, c: Value) -> Result<Value, String> {
    if let Type::Optional(inner) = ty
        && matches!(op, 7 | 8)
    {
        let same = if a.hi == 0 || b.hi == 0 {
            a.hi == b.hi
        } else {
            let inner = Type::from_id(inner).ok_or("invalid Optional type")?;
            let payload = |value: Value| -> Result<Value, String> {
                if value.hi == 2 {
                    let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
                    let value = storage
                        .values
                        .get(&value.lo)
                        .ok_or("invalid boxed Optional value")?;
                    // SAFETY: the managed allocation is owned by storage while locked.
                    Ok(unsafe { *value.as_ref() })
                } else {
                    Ok(Value {
                        lo: value.lo,
                        hi: 0,
                    })
                }
            };
            let (a, b) = (payload(a)?, payload(b)?);
            if matches!(inner, Type::Class(_)) {
                a == b
            } else {
                operation(7, inner, a, b, Value::default())?.lo != 0
            }
        };
        return Ok(Value {
            lo: (if op == 7 { same } else { !same }) as u64,
            hi: 0,
        });
    }
    if let Type::List(inner) = ty {
        return list_operation(op, inner, a, b, c);
    }
    if ty == Type::Char {
        let a = scalar(a)?;
        let b = scalar(b)?;
        let result = match op {
            7 => a == b,
            8 => a != b,
            9 => a < b,
            10 => a <= b,
            11 => a > b,
            12 => a >= b,
            _ => return Err("invalid char operation".into()),
        };
        return Ok(Value {
            lo: result as u64,
            hi: 0,
        });
    }
    if ty.integer() {
        let (a, b, c) = (a.integer(ty), b.integer(ty), c.integer(ty));
        if (7..=12).contains(&op) {
            let result = match op {
                7 => a == b,
                8 => a != b,
                9 => a < b,
                10 => a <= b,
                11 => a > b,
                12 => a >= b,
                _ => unreachable!(),
            };
            return Ok(Value {
                lo: result as u64,
                hi: 0,
            });
        }
        let value = match op {
            0 => a.checked_add(b),
            1 => a.checked_sub(b),
            2 => a.checked_mul(b),
            3 => a.checked_div(b),
            13 => a.checked_rem(b),
            23 => checked_power(a, b),
            4 => a.checked_neg(),
            6 if b <= c => Some(a.clamp(b, c)),
            _ => None,
        }
        .ok_or("arithmetic overflow, division by zero or invalid clamp range")?;
        return integer(value, ty);
    }
    if let Type::Enum(id) = ty
        && matches!(op, 7 | 8)
    {
        let layout = OPTIONAL_STORAGE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enum_layouts
            .get(&id)
            .cloned();
        if let Some(layout) = layout {
            let equal = if a.hi != b.hi {
                false
            } else {
                let fields = layout
                    .get(a.hi as usize)
                    .ok_or("invalid enum discriminant")?;
                if a.lo == 0 || b.lo == 0 {
                    return Err("invalid enum payload pointer".into());
                }
                let mut equal = true;
                for (index, field_ty) in fields.iter().enumerate() {
                    // SAFETY: checked compiler values point to live arrays with this layout.
                    let left = unsafe { *(a.lo as *const Value).add(index) };
                    let right = unsafe { *(b.lo as *const Value).add(index) };
                    if operation(7, *field_ty, left, right, Value::default())?.lo == 0 {
                        equal = false;
                        break;
                    }
                }
                equal
            };
            return Ok(Value {
                lo: (if op == 7 { equal } else { !equal }) as u64,
                hi: 0,
            });
        }
    }
    if matches!(
        ty,
        Type::Bool | Type::None | Type::Enum(_) | Type::Offset(_)
    ) && matches!(op, 7 | 8)
    {
        return Ok(Value {
            lo: (if op == 7 { a == b } else { a != b }) as u64,
            hi: 0,
        });
    }
    match ty {
        Type::F32 => floating::<Single>(op, a, b, c),
        Type::F64 => floating::<Double>(op, a, b, c),
        Type::F128 => floating::<Quad>(op, a, b, c),
        _ => Err(format!("arithmetic is not supported for {ty}")),
    }
}

fn checked_power(mut base: i128, mut exponent: i128) -> Option<i128> {
    if exponent < 0 {
        return None;
    }
    let mut result = 1_i128;
    while exponent > 0 {
        if exponent & 1 != 0 {
            result = result.checked_mul(base)?;
        }
        exponent >>= 1;
        if exponent > 0 {
            base = base.checked_mul(base)?;
        }
    }
    Some(result)
}
/// Collects unreferenced runtime allocations.
///
/// # Safety
/// All live native Value aliases must be reachable from roots. Other threads
/// must not access these managed allocations while collection runs. Threads
/// holding independently owned async values do not access this heap. No owned
/// allocation scopes may retain allocations in the compatibility collector.
pub unsafe fn collect_optional_storage(roots: &[Value]) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        storage.owners.is_empty(),
        "tracing collection cannot reclaim owned allocations"
    );
    let mut reachable = std::collections::HashSet::new();
    let mut pending = roots.iter().map(|value| value.lo).collect::<Vec<_>>();
    while let Some(pointer) = pending.pop() {
        if !reachable.insert(pointer) {
            continue;
        }
        if let Some(value) = storage.values.get(&pointer) {
            // SAFETY: collection requires quiescent users and owns this allocation.
            pending.push(unsafe { value.as_ref() }.lo);
        }
        if let Some((&base, fields)) = storage.objects.range(..=pointer).next_back()
            && pointer - base < (fields.0.len() * std::mem::size_of::<Value>()) as u64
            && (base == pointer || reachable.insert(base))
        {
            // SAFETY: registered aggregate storage is live and users are quiescent.
            pending.extend(unsafe { fields.as_ref() }.iter().map(|value| value.lo));
        }
    }
    storage
        .values
        .retain(|pointer, _| reachable.contains(pointer));
    storage
        .objects
        .retain(|pointer, _| reachable.contains(pointer));
    let dead_keys = storage
        .resources
        .keys()
        .filter(|pointer| !reachable.contains(pointer))
        .copied()
        .collect::<Vec<_>>();
    let dead_resources = dead_keys
        .into_iter()
        .filter_map(|pointer| storage.resources.remove(&pointer))
        .collect::<Vec<_>>();
    storage.allocations = 0;
    COLLECTION_DUE.store(false, std::sync::atomic::Ordering::Release);
    drop(storage);
    drop(dead_resources);
}

/// Amortizes tracing over new allocations instead of scanning on every statement.
pub fn optional_collection_due() -> bool {
    COLLECTION_DUE.load(std::sync::atomic::Ordering::Acquire)
}

/// Releases optional payload storage after all values and their aliases are dead.
///
/// # Safety
/// No thread may read or allocate optional values until this function returns,
/// and no previously boxed optional value may be used afterwards. Ownership
/// scopes must first run their lifecycle callbacks and release backing owners.
pub unsafe fn clear_optional_storage() {
    let mut locked = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        locked.owners.is_empty(),
        "owned allocations require scope destruction"
    );
    let storage = std::mem::take(&mut *locked);
    COLLECTION_DUE.store(false, std::sync::atomic::Ordering::Release);
    drop(locked);
    drop(storage);
}

// Copying a Value does not transfer backing ownership. The selected compiler
// mode uses either native tracing roots or generation-tagged allocation scopes.
#[derive(Default)]
struct OptionalStorage {
    allocations: usize,
    next_owner: u64,
    next_return: u64,
    returns: HashMap<u64, ProvisionalReturn>,
    destroyed_classes: std::collections::HashSet<(u64, u64)>,
    class_layouts: HashMap<u32, Vec<Type>>,
    enum_layouts: HashMap<u32, Vec<Vec<Type>>>,
    captured_classes: std::collections::HashSet<(u64, u64)>,
    contained_classes: std::collections::HashSet<(u64, u64)>,
    destruction_before: HashMap<(u64, u64), std::collections::HashSet<(u64, u64)>>,
    destructors: HashMap<u64, OwnedDestructor>,
    destructor_templates: HashMap<u64, OwnedDestructor>,
    owners: HashMap<(AllocationKind, u64), AllocationOwner>,
    resources: HashMap<u64, std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    values: HashMap<u64, OwnedAllocation<Value>>,
    objects: std::collections::BTreeMap<u64, OwnedAllocation<[Value]>>,
}

impl OptionalStorage {
    fn record_allocation(&mut self, kind: AllocationKind, pointer: u64) {
        let scope = OWNED_SCOPES.with_borrow(|scopes| scopes.len().checked_sub(1));
        if let Some(scope) = scope {
            self.next_owner = self
                .next_owner
                .checked_add(1)
                .expect("allocation generation overflow");
            let generation = self.next_owner;
            self.owners.insert(
                (kind, pointer),
                AllocationOwner {
                    scope,
                    generation,
                    returning: None,
                },
            );
            OWNED_SCOPES.with_borrow_mut(|scopes| {
                scopes[scope].push(AllocationRecord {
                    kind,
                    pointer,
                    generation,
                })
            });
            return;
        }
        self.allocations += 1;
        let live_before_allocations =
            (self.values.len() + self.objects.len() + self.resources.len())
                .saturating_sub(self.allocations);
        COLLECTION_DUE.store(
            self.allocations >= 256.max(live_before_allocations),
            std::sync::atomic::Ordering::Release,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum AllocationKind {
    Resource,
    Value,
    Object,
}

#[derive(Clone, Copy)]
struct AllocationOwner {
    scope: usize,
    generation: u64,
    returning: Option<u64>,
}
#[derive(Clone, Copy)]
struct AllocationRecord {
    kind: AllocationKind,
    pointer: u64,
    generation: u64,
}
type AllocationScope = Vec<AllocationRecord>;
thread_local! {
    static OWNED_SCOPES: std::cell::RefCell<Vec<AllocationScope>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Start an allocation scope using the existing storage owners. The returned
/// marker restores the previous depth, including on exceptional unwinding.
pub fn ownership_scopes_active() -> bool {
    OWNED_SCOPES.with_borrow(|scopes| !scopes.is_empty())
}

pub fn enter_owned_scope() -> usize {
    OWNED_SCOPES.with_borrow_mut(|scopes| {
        let marker = scopes.len();
        scopes.push(Vec::new());
        marker
    })
}

/// A compiler callback for one successfully initialized native object.
#[derive(Clone, Copy)]
struct OwnedDestructor {
    invoke: unsafe extern "C" fn(usize, *const Value),
    context: usize,
}

/// Attach a lifecycle callback to a live, uniquely registered object allocation.
///
/// # Safety
/// The callback must obey its ABI, cannot retain the receiver, and must return
/// normally. All backing storage remains live until every ending hook finishes.
pub unsafe fn register_owned_destructor(
    pointer: u64,
    invoke: unsafe extern "C" fn(usize, *const Value),
    context: usize,
) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        storage
            .owners
            .contains_key(&(AllocationKind::Object, pointer)),
        "destructor requires an owned object"
    );
    assert!(
        storage
            .destructor_templates
            .insert(pointer, OwnedDestructor { invoke, context })
            .is_none(),
        "object already initialized"
    );
    let owner = storage.owners[&(AllocationKind::Object, pointer)];
    OWNED_SCOPES.with_borrow_mut(|scopes| {
        scopes[owner.scope].push(AllocationRecord {
            kind: AllocationKind::Object,
            pointer,
            generation: owner.generation,
        })
    });
    assert!(
        storage
            .destructors
            .insert(pointer, OwnedDestructor { invoke, context })
            .is_none(),
        "object already initialized"
    );
}

/// Copy or transfer the source object's lifecycle obligation to its value copy.
///
/// # Safety
/// Both pointers name live object allocations; destination is a fresh clone.
pub unsafe fn clone_owned_destructor(source: u64, destination: u64, transfer: bool) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let captured = storage
        .owners
        .get(&(AllocationKind::Object, source))
        .is_some_and(|owner| {
            storage
                .captured_classes
                .contains(&(source, owner.generation))
        });
    let destructor = if transfer && !captured {
        storage.destructors.remove(&source)
    } else {
        storage.destructor_templates.get(&source).copied()
    };
    if let Some(destructor) = destructor {
        let source_owner = storage.owners[&(AllocationKind::Object, source)];
        let destination_owner = storage.owners[&(AllocationKind::Object, destination)];
        if let Some(children) = storage
            .destruction_before
            .get(&(source, source_owner.generation))
            .cloned()
        {
            storage
                .destruction_before
                .insert((destination, destination_owner.generation), children);
        }

        assert!(
            storage
                .owners
                .contains_key(&(AllocationKind::Object, destination))
        );
        storage.destructor_templates.insert(destination, destructor);
        assert!(
            storage
                .destructors
                .insert(destination, destructor)
                .is_none()
        );
    }
}

/// Keep a Class lifecycle obligation with its owner while aliases may exist.
pub fn capture_owned_class(pointer: u64) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = storage
        .owners
        .get(&(AllocationKind::Object, pointer))
        .copied()
    {
        storage.captured_classes.insert((pointer, owner.generation));
    }
}

/// Capture references in an alias of a typed aggregate, including List elements.
///
/// # Safety
/// Value and its declared layout are live and all native accesses are quiescent.
pub unsafe fn capture_owned_value(value: Value, ty: Type) {
    fn classes(ty: Type) -> bool {
        match ty {
            Type::Class(_) | Type::Enum(_) => true,
            Type::List(inner) | Type::Optional(inner) => Type::from_id(inner).is_some_and(classes),
            _ => false,
        }
    }
    if !classes(ty) {
        return;
    }
    let Some(current) = OWNED_SCOPES.with_borrow(|scopes| scopes.len().checked_sub(1)) else {
        return;
    };
    let graph = unsafe { transfer_owned_typed_value(value, ty, current) };
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.captured_classes.extend(graph.classes);
}

/// Explicit removal consumes only an unborrowed object's obligation. Scope
/// destruction remains responsible for conservatively captured objects.
///
/// # Safety
/// Pointer identifies live, quiescent owned class storage.
pub unsafe fn request_owned_destructor(pointer: u64) {
    let captured = {
        let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
        storage
            .owners
            .get(&(AllocationKind::Object, pointer))
            .is_some_and(|owner| {
                storage
                    .captured_classes
                    .contains(&(pointer, owner.generation))
                    || storage
                        .contained_classes
                        .contains(&(pointer, owner.generation))
            })
    };
    if !captured {
        unsafe { run_owned_destructor(pointer) };
    }
}

/// Execute and consume a lifecycle obligation, including explicit removal.
/// Mark it consumed before invoking user code, preventing reentrant dispatch.
///
/// # Safety
/// The object and all referenced storage are live and quiescent.
pub unsafe fn run_owned_destructor(pointer: u64) {
    let destructor = OPTIONAL_STORAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .destructors
        .remove(&pointer);
    if let Some(destructor) = destructor {
        {
            let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
            let generation = storage.owners[&(AllocationKind::Object, pointer)].generation;
            let identity = (pointer, generation);
            storage.destroyed_classes.insert(identity);
        }
        let value = Value { lo: pointer, hi: 0 };
        unsafe { (destructor.invoke)(destructor.context, &value) };
    }
}

/// Free every allocation made in this scope and nested scopes, in reverse
/// allocation order. This does not trace pointers or destroy borrowed storage.
///
/// # Safety
/// No value allocated in the scopes being ended may be accessed afterwards.
/// All native heap access must be quiescent during destruction. Resource Drop
/// implementations must not panic or leave new native allocations unscoped.
pub unsafe fn leave_owned_scope(marker: usize) {
    let mut positions = OWNED_SCOPES.with_borrow(|scopes| {
        assert!(marker <= scopes.len(), "invalid allocation scope marker");
        vec![0; scopes.len() - marker]
    });
    let mut pending = std::collections::BinaryHeap::new();
    loop {
        let additions = OWNED_SCOPES.with_borrow(|scopes| {
            assert_eq!(
                scopes.len(),
                marker + positions.len(),
                "callback left an allocation scope open"
            );
            let mut additions = Vec::new();
            for (offset, position) in positions.iter_mut().enumerate() {
                let scope = marker + offset;
                additions.extend(
                    scopes[scope][*position..]
                        .iter()
                        .map(|record| (scope, *record)),
                );
                *position = scopes[scope].len();
            }
            additions
        });
        {
            let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
            for (scope, record) in additions {
                if record.kind == AllocationKind::Object
                    && storage.destructors.contains_key(&record.pointer)
                {
                    pending.push((scope, record.generation, record.pointer));
                }
            }
        }
        let mut blocked = Vec::new();
        let next = {
            let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
            let mut next = None;
            while let Some((scope, generation, pointer)) = pending.pop() {
                let live = storage
                    .owners
                    .get(&(AllocationKind::Object, pointer))
                    .is_some_and(|owner| owner.scope == scope && owner.generation == generation)
                    && storage.destructors.contains_key(&pointer);
                if !live {
                    continue;
                }
                let parent_pending = storage.destruction_before.iter().any(
                    |(&(parent, parent_generation), children)| {
                        children.contains(&(pointer, generation))
                            && storage.destructors.contains_key(&parent)
                            && storage
                                .owners
                                .get(&(AllocationKind::Object, parent))
                                .is_some_and(|owner| {
                                    owner.scope >= marker && owner.generation == parent_generation
                                })
                    },
                );
                if parent_pending {
                    blocked.push((scope, generation, pointer));
                } else {
                    next = Some(pointer);
                    break;
                }
            }
            // No acyclic candidate remains. Circular fields cannot all precede
            // each other; use the documented generation order within the cycle.
            if next.is_none() && !blocked.is_empty() {
                // Follow incoming ownership edges to an actual cycle. A child
                // merely downstream of a cycle must still wait for its parent.
                let mut path = Vec::new();
                let mut current = (blocked[0].2, blocked[0].1);
                loop {
                    if let Some(begin) = path.iter().position(|node| *node == current) {
                        let chosen = *path[begin..]
                            .iter()
                            .max_by_key(|(_, generation)| *generation)
                            .expect("nonempty cycle");
                        let index = blocked
                            .iter()
                            .position(|(_, generation, pointer)| (*pointer, *generation) == chosen)
                            .expect("pending cycle member");
                        next = Some(blocked.remove(index).2);
                        break;
                    }
                    path.push(current);
                    current = storage
                        .destruction_before
                        .iter()
                        .filter_map(|(&(parent, generation), children)| {
                            (children.contains(&current)
                                && storage.destructors.contains_key(&parent)
                                && storage
                                    .owners
                                    .get(&(AllocationKind::Object, parent))
                                    .is_some_and(|owner| {
                                        owner.scope >= marker && owner.generation == generation
                                    }))
                            .then_some((parent, generation))
                        })
                        .max_by_key(|(_, generation)| *generation)
                        .expect("blocked object has a pending parent");
                }
            }
            next
        };
        pending.extend(blocked);
        let Some(pointer) = next else { break };
        unsafe { run_owned_destructor(pointer) };
        // A callback can promote newly initialized fields into an ending scope.
        // Enqueue those obligations before older callbacks, without rescanning
        // backing storage or treating numeric words as references.
    }
    // Keep ending scopes active while callbacks execute: they are ancestors
    // of callback frames, so returning a borrowed field cannot promote an
    // ending allocation into a callback frame and free it prematurely.
    let ended = OWNED_SCOPES.with_borrow_mut(|scopes| scopes.split_off(marker));
    let mut ordered = ended.into_iter().enumerate().rev().collect::<Vec<_>>();
    for (_, scope) in &mut ordered {
        scope.sort_unstable_by_key(|record| record.generation);
    }
    for (offset, scope) in ordered {
        for record in scope.into_iter().rev() {
            let AllocationRecord {
                kind,
                pointer,
                generation,
            } = record;
            {
                let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
                if !storage.owners.get(&(kind, pointer)).is_some_and(|owner| {
                    owner.scope == marker + offset && owner.generation == generation
                }) {
                    continue;
                }
                if kind == AllocationKind::Object {
                    assert!(
                        !storage.destructors.contains_key(&pointer),
                        "pending destructor cannot be freed"
                    );
                }
                storage.owners.remove(&(kind, pointer));
                if kind == AllocationKind::Object {
                    storage.destructor_templates.remove(&pointer);
                    storage.captured_classes.remove(&(pointer, generation));
                    storage.contained_classes.remove(&(pointer, generation));
                    storage.destroyed_classes.remove(&(pointer, generation));
                    storage.destruction_before.remove(&(pointer, generation));
                }
            }
            // Remove one unique backing owner under the lock, then drop it
            // outside the lock so host resource destructors can run safely.
            match kind {
                AllocationKind::Resource => {
                    let value = OPTIONAL_STORAGE
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .resources
                        .remove(&pointer);
                    drop(value);
                }
                AllocationKind::Value => {
                    let value = OPTIONAL_STORAGE
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .values
                        .remove(&pointer);
                    drop(value);
                }
                AllocationKind::Object => {
                    let value = OPTIONAL_STORAGE
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .objects
                        .remove(&pointer);
                    drop(value);
                }
            }
        }
    }
}

/// Conservatively transfer registered pointers reachable from a native value.
/// Compiler emission uses transfer_owned_typed_value for exact lifecycle edges.
/// Ancestor allocations retain their existing owner. This walks only the value
/// being transferred: it never scans roots, sweeps garbage or clones payloads.
///
/// # Safety
/// The value and every reachable native pointer must be live and quiescent.
/// The destination scope must outlive all future uses of the transferred value.
pub unsafe fn promote_owned_value(value: Value, destination: usize) {
    unsafe { transfer_owned_value(value, destination) };
}

/// Register immutable compiler type metadata, separate from user allocations.
pub fn describe_owned_class(id: u32, fields: Vec<Type>) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(previous) = storage.class_layouts.insert(id, fields.clone()) {
        assert_eq!(previous, fields, "class ownership layout changed");
    }
}

/// Register the payload layout of each variant in discriminant order.
/// An enum value stores its object pointer in `lo` and discriminant in `hi`.
pub fn describe_owned_enum(id: u32, variants: Vec<Vec<Type>>) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(previous) = storage.enum_layouts.insert(id, variants.clone()) {
        assert_eq!(previous, variants, "enum ownership layout changed");
    }
}

/// Register one variant when layouts are emitted incrementally by a backend.
pub fn describe_owned_enum_variant(id: u32, variant: u32, fields: Vec<Type>) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let variants = storage.enum_layouts.entry(id).or_default();
    let index = variant as usize;
    assert!(
        index <= variants.len(),
        "enum variants must be registered in order"
    );
    if index == variants.len() {
        variants.push(fields);
    } else {
        assert_eq!(variants[index], fields, "enum ownership layout changed");
    }
}

/// Transfer only typed heap edges, never interpreting numeric payloads as roots.
///
/// # Safety
/// Value has the declared type, all reachable allocations are live/quiescent,
/// and compiler class layouts are registered before any class transfer.
pub unsafe fn transfer_owned_typed_value(
    value: Value,
    ty: Type,
    destination: usize,
) -> OwnedTransfer {
    OWNED_SCOPES.with_borrow(|scopes| assert!(destination < scopes.len()));
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pending = vec![(value, ty)];
    let mut seen = std::collections::HashSet::new();
    let mut moved = Vec::new();
    let mut classes = Vec::new();
    let mut visited = Vec::new();
    while let Some((value, ty)) = pending.pop() {
        let identity = match ty {
            Type::List(Type::CHAR_ID) => Some((AllocationKind::Resource, value.lo)),
            Type::Class(_) | Type::List(_) => Some((AllocationKind::Object, value.lo)),
            Type::Enum(id) if storage.enum_layouts.contains_key(&id) => {
                Some((AllocationKind::Object, value.lo))
            }
            Type::Optional(_) if value.hi == 2 => Some((AllocationKind::Value, value.lo)),
            _ => None,
        };
        if identity.is_some_and(|key| seen.contains(&key)) {
            continue;
        }

        let key = match ty {
            Type::Optional(inner) => {
                if value.hi == 0 {
                    continue;
                }
                let inner = Type::from_id(inner).expect("valid optional type");
                if value.hi == 2 {
                    if let Some(payload) = storage.values.get(&value.lo) {
                        pending.push((unsafe { *payload.as_ref() }, inner));
                        Some((AllocationKind::Value, value.lo))
                    } else {
                        None
                    }
                } else {
                    pending.push((
                        Value {
                            lo: value.lo,
                            hi: 0,
                        },
                        inner,
                    ));
                    None
                }
            }
            Type::List(Type::CHAR_ID) => storage
                .resources
                .contains_key(&value.lo)
                .then_some((AllocationKind::Resource, value.lo)),
            Type::List(inner) => {
                if let Some(fields) = storage.objects.get(&value.lo) {
                    let fields = unsafe { fields.as_ref() };
                    assert_eq!(fields.len(), value.hi as usize, "List layout mismatch");
                    let inner = Type::from_id(inner).expect("valid List type");
                    pending.extend(fields.iter().map(|value| (*value, inner)));
                    Some((AllocationKind::Object, value.lo))
                } else {
                    None
                }
            }
            Type::Class(id) => {
                if let Some(fields) = storage.objects.get(&value.lo) {
                    let fields = unsafe { fields.as_ref() };
                    let layout = storage
                        .class_layouts
                        .get(&id)
                        .expect("registered class ownership layout");
                    assert!(fields.len() >= layout.len());
                    pending.extend(fields.iter().zip(layout).map(|(value, ty)| (*value, *ty)));
                    Some((AllocationKind::Object, value.lo))
                } else {
                    None
                }
            }
            Type::Enum(id) if storage.enum_layouts.contains_key(&id) => {
                if let Some(fields) = storage.objects.get(&value.lo) {
                    let fields = unsafe { fields.as_ref() };
                    let layout = storage.enum_layouts[&id]
                        .get(value.hi as usize)
                        .expect("valid enum discriminant");
                    assert_eq!(
                        fields.len(),
                        layout.len().max(1),
                        "enum payload layout mismatch"
                    );
                    pending.extend(fields.iter().zip(layout).map(|(value, ty)| (*value, *ty)));
                    Some((AllocationKind::Object, value.lo))
                } else {
                    None
                }
            }
            Type::Task(_) | Type::Actor(_) | Type::Channel(_) => storage
                .resources
                .contains_key(&value.lo)
                .then_some((AllocationKind::Resource, value.lo)),
            _ => None,
        };
        let Some((kind, pointer)) = key else { continue };
        if !seen.insert((kind, pointer)) {
            continue;
        }
        if let Some(owner) = storage.owners.get(&(kind, pointer)) {
            visited.push(AllocationRecord {
                kind,
                pointer,
                generation: owner.generation,
            });
        }
        if matches!(ty, Type::Class(_))
            && let Some(owner) = storage.owners.get(&(kind, pointer))
        {
            classes.push((pointer, owner.generation));
        }
        if let Some(owner) = storage.owners.get_mut(&(kind, pointer))
            && owner.scope > destination
        {
            owner.scope = destination;
            moved.push(AllocationRecord {
                kind,
                pointer,
                generation: owner.generation,
            });
        }
    }
    drop(storage);
    moved.sort_unstable_by_key(|record| record.generation);
    OWNED_SCOPES.with_borrow_mut(|scopes| scopes[destination].extend(moved.iter().copied()));
    OwnedTransfer {
        destination,
        records: moved,
        classes,
        visited,
    }
}

/// The exact newly transferred owners, for rolling back a failed return.
pub struct OwnedTransfer {
    destination: usize,
    records: Vec<AllocationRecord>,
    classes: Vec<(u64, u64)>,
    visited: Vec<AllocationRecord>,
}

/// Transfer a live graph and retain its exact ownership transaction.
///
/// # Safety
/// Same contract as promote_owned_value; no transferred value may be observed
/// externally before the caller decides whether to roll back the transaction.
pub unsafe fn transfer_owned_value(value: Value, destination: usize) -> OwnedTransfer {
    OWNED_SCOPES
        .with_borrow(|scopes| assert!(destination < scopes.len(), "invalid destination scope"));
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut pending = vec![value.lo];
    let mut seen = std::collections::HashSet::new();
    let mut moved = Vec::new();
    while let Some(pointer) = pending.pop() {
        let key = if storage.values.contains_key(&pointer) {
            Some((AllocationKind::Value, pointer))
        } else if storage.resources.contains_key(&pointer) {
            Some((AllocationKind::Resource, pointer))
        } else if let Some((&base, fields)) = storage.objects.range(..=pointer).next_back()
            && (base == pointer
                || pointer - base < (fields.0.len() * std::mem::size_of::<Value>()) as u64)
        {
            Some((AllocationKind::Object, base))
        } else {
            None
        };
        let Some((kind, base)) = key else {
            continue;
        };
        if !seen.insert((kind, base)) {
            continue;
        }
        match kind {
            AllocationKind::Value => {
                // SAFETY: the registry owns this live box and callers ensure quiescence.
                pending.push(unsafe { storage.values[&base].as_ref() }.lo);
            }
            AllocationKind::Object => {
                // SAFETY: the registry owns this live array and callers ensure quiescence.
                pending.extend(
                    unsafe { storage.objects[&base].as_ref() }
                        .iter()
                        .map(|field| field.lo),
                );
            }
            _ => {}
        }
        if let Some(owner) = storage.owners.get_mut(&(kind, base))
            && owner.scope > destination
        {
            owner.scope = destination;
            moved.push(AllocationRecord {
                kind,
                pointer: base,
                generation: owner.generation,
            });
        }
    }
    drop(storage);
    moved.sort_unstable_by_key(|record| record.generation);
    OWNED_SCOPES.with_borrow_mut(|scopes| scopes[destination].extend(moved.iter().copied()));
    OwnedTransfer {
        destination,
        records: moved,
        classes: Vec::new(),
        visited: Vec::new(),
    }
}

/// Mark class references owned by a container without turning a whole-container
/// temporary move into an independent value copy.
///
/// # Safety
/// Value is live with registered layouts and is being initialized or cloned.
pub unsafe fn contain_owned_value(value: Value, ty: Type) {
    let current = OWNED_SCOPES
        .with_borrow(|scopes| scopes.len().checked_sub(1).expect("owned container scope"));
    let graph = unsafe { transfer_owned_typed_value(value, ty, current) };
    let root = matches!(ty, Type::Class(_)).then_some(value.lo);
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    for identity in graph.classes {
        if Some(identity.0) != root {
            storage.contained_classes.insert(identity);
        }
    }
}

/// Order a parent's removal before newly installed nested class fields.
/// Cycles use deterministic generation order with all storage still live.
///
/// # Safety
/// Parent is a live owned class and the transfer describes its installed field.
pub unsafe fn order_owned_field(parent: u64, transfer: &OwnedTransfer) {
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    update_owned_return_field(&mut storage, parent, transfer);
    let parent_owner = storage.owners[&(AllocationKind::Object, parent)];
    let parent = (parent, parent_owner.generation);
    storage
        .destruction_before
        .entry(parent)
        .or_default()
        .extend(
            transfer
                .classes
                .iter()
                .copied()
                .filter(|child| *child != parent),
        );
}

struct ProvisionalReturn {
    destination: usize,
    records: Vec<AllocationRecord>,
    escaped: bool,
}
/// A result protected while its function runs potentially failing cleanup.
#[must_use = "a provisional return must be committed or rolled back"]
pub struct OwnedReturn(Option<u64>);

/// Start a provisional typed result transfer.
///
/// # Safety
/// Result is live and not observed by the caller; destination is active.
pub unsafe fn begin_owned_return(value: Value, ty: Type, destination: usize) -> OwnedReturn {
    let transfer = unsafe { transfer_owned_typed_value(value, ty, destination) };
    if transfer.records.is_empty() {
        return OwnedReturn(None);
    }
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.next_return = storage
        .next_return
        .checked_add(1)
        .expect("return transaction overflow");
    let id = storage.next_return;
    let mut escaped = false;
    for record in &transfer.records {
        let previous = storage.owners[&(record.kind, record.pointer)].returning;
        if let Some(previous) = previous {
            if let Some(other) = storage.returns.get_mut(&previous) {
                other.escaped = true;
            }
            escaped = true;
        } else {
            storage
                .owners
                .get_mut(&(record.kind, record.pointer))
                .expect("transferred owner")
                .returning = Some(id);
        }
    }
    storage.returns.insert(
        id,
        ProvisionalReturn {
            destination,
            records: transfer.records,
            escaped,
        },
    );
    OwnedReturn(Some(id))
}

/// Complete a provisional return. Escaped results keep their allocation owners;
/// rollback cannot invalidate aliases published by a destructor into an ancestor.
///
/// # Safety
/// Caller has not used the result. All callback mutation uses owned field barriers.
pub unsafe fn end_owned_return(token: OwnedReturn, failed: bool) {
    let Some(id) = token.0 else { return };
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let group = storage
        .returns
        .remove(&id)
        .expect("active return transaction");
    let mut records = Vec::new();
    for record in group.records {
        if let Some(owner) = storage.owners.get_mut(&(record.kind, record.pointer))
            && owner.generation == record.generation
            && owner.returning == Some(id)
        {
            owner.returning = None;
            records.push(record);
        }
    }
    drop(storage);
    if failed && !group.escaped {
        unsafe {
            reclaim_failed_transfer(OwnedTransfer {
                destination: group.destination,
                records,
                classes: Vec::new(),
                visited: Vec::new(),
            })
        };
    }
}

/// Inspect exact edges without changing ownership and reject promotion of an
/// object currently executing its removal hook into a longer-lived container.
///
/// # Safety
/// Values and object are live and match their declared types/layouts.
pub unsafe fn check_owned_field(object: u64, value: Value, ty: Type) -> Result<(), String> {
    let current = OWNED_SCOPES.with_borrow(|scopes| {
        scopes
            .len()
            .checked_sub(1)
            .expect("active field write scope")
    });
    let graph = unsafe { transfer_owned_typed_value(value, ty, current) };
    let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let destination = storage.owners[&(AllocationKind::Object, object)].scope;
    for record in graph.visited {
        if record.kind == AllocationKind::Object
            && storage
                .destroyed_classes
                .contains(&(record.pointer, record.generation))
            && storage.owners[&(record.kind, record.pointer)].scope > destination
        {
            return Err(
                "a value whose removal hook has started cannot escape into a longer-lived object"
                    .into(),
            );
        }
    }
    Ok(())
}

// Track new private fields and aliases published while a result is provisional.
fn update_owned_return_field(storage: &mut OptionalStorage, parent: u64, transfer: &OwnedTransfer) {
    let parent_owner = storage.owners[&(AllocationKind::Object, parent)];
    let incoming = transfer
        .visited
        .iter()
        .filter_map(|record| {
            storage
                .owners
                .get(&(record.kind, record.pointer))
                .filter(|owner| owner.generation == record.generation)
                .and_then(|owner| owner.returning)
        })
        .collect::<std::collections::HashSet<_>>();
    for id in incoming {
        if parent_owner.returning == Some(id) {
            continue;
        }
        if let Some(group) = storage.returns.get_mut(&id)
            && parent_owner.scope <= group.destination
        {
            group.escaped = true;
            if let Some(parent) = parent_owner
                .returning
                .and_then(|parent| storage.returns.get_mut(&parent))
            {
                parent.escaped = true;
            }
        }
    }
    if let Some(id) = parent_owner.returning {
        let mut joined = Vec::new();
        for record in &transfer.records {
            if let Some(owner) = storage.owners.get_mut(&(record.kind, record.pointer))
                && owner.generation == record.generation
                && owner.returning.is_none()
            {
                owner.returning = Some(id);
                joined.push(*record);
            }
        }
        if let Some(group) = storage.returns.get_mut(&id) {
            group.records.extend(joined);
        }
    }
}

/// Destroy only newly transferred return storage after exceptional cleanup.
/// Borrowed caller allocations retain their existing owners.
///
/// # Safety
/// No caller has observed the return value. The transfer's destination remains
/// active, and all transferred native accesses are quiescent.
pub unsafe fn reclaim_failed_transfer(transfer: OwnedTransfer) {
    let marker = enter_owned_scope();
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut records = Vec::new();
    for record in transfer.records {
        if let Some(owner) = storage.owners.get_mut(&(record.kind, record.pointer))
            && owner.scope == transfer.destination
            && owner.generation == record.generation
        {
            owner.scope = marker;
            records.push(record);
        }
    }
    drop(storage);
    OWNED_SCOPES.with_borrow_mut(|scopes| scopes[marker].extend(records));
    unsafe { leave_owned_scope(marker) };
}

/// Allocation scope owning this live class buffer.
///
/// # Safety
/// pointer must identify an owned class allocation, not an interior pointer.
pub unsafe fn owned_object_scope(pointer: u64) -> usize {
    OPTIONAL_STORAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .owners
        .get(&(AllocationKind::Object, pointer))
        .expect("owned object must be live")
        .scope
}

/// Reclaim an exclusively owned scalar List tree using its exact element type.
/// Unlike a root release, this returns the original array storage to the allocator.
///
/// # Safety
/// No alias may retain any array in this tree. The verifier must exclude
/// shared parameter borrows, optionals, offset targets and alias disconnections.
/// A mutable scalar-List parameter is an independent copy or exclusive loan;
/// generated callers retire an exclusively loaned root before the call.
pub unsafe fn release_owned_list(value: Value, ty: Type) {
    let mut pending = vec![(value, ty)];
    let mut seen = std::collections::HashSet::new();
    let mut records = Vec::new();
    let mut arrays = Vec::new();
    let mut resources = Vec::new();
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    while let Some((value, ty)) = pending.pop() {
        let Type::List(inner) = ty else { continue };
        if value.lo == 0 || !seen.insert(value.lo) {
            continue;
        }
        if inner == Type::CHAR_ID {
            let owner = storage
                .owners
                .remove(&(AllocationKind::Resource, value.lo))
                .expect("character List must have an allocation owner");
            resources.push(
                storage
                    .resources
                    .remove(&value.lo)
                    .expect("character List storage must be live"),
            );
            records.push((
                owner.scope,
                value.lo,
                owner.generation,
                AllocationKind::Resource,
            ));
            continue;
        }
        let Some(array) = storage.objects.get(&value.lo) else {
            assert_eq!(value.hi, 0, "exclusive List storage must be live");
            continue;
        };
        // SAFETY: the registry uniquely owns this array; the caller proves no access overlaps.
        let fields = unsafe { array.as_ref() };
        assert_eq!(
            fields.len(),
            value.hi as usize,
            "invalid List backing length"
        );
        let inner = Type::from_id(inner).expect("valid List element type");
        if matches!(inner, Type::List(_)) {
            pending.extend(fields.iter().map(|value| (*value, inner)));
        }
        let owner = storage
            .owners
            .remove(&(AllocationKind::Object, value.lo))
            .expect("List must have an allocation owner");
        assert!(
            !storage.destructors.contains_key(&value.lo),
            "List storage cannot carry a class destructor"
        );
        arrays.push(storage.objects.remove(&value.lo).expect("checked array"));
        records.push((
            owner.scope,
            value.lo,
            owner.generation,
            AllocationKind::Object,
        ));
    }
    drop(storage);
    OWNED_SCOPES.with_borrow_mut(|scopes| {
        for (scope, pointer, generation, kind) in records {
            scopes[scope].retain(|record| {
                record.kind != kind || record.pointer != pointer || record.generation != generation
            });
        }
    });
    drop(arrays);
    drop(resources);
}

/// Number of live backing owners, for reclamation tests and host diagnostics.
/// This includes compatibility-mode allocations outside ownership scopes.
pub fn live_storage_allocations() -> usize {
    let storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.values.len() + storage.objects.len() + storage.resources.len()
}

// Updated under the heap lock; scalar-only safepoints need only an atomic load.
static COLLECTION_DUE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Keep ownership without retaining a Box's exclusive aliasing guarantees after
// its pointer has been published to generated code. Rebuild the Box only to free.
struct OwnedAllocation<T: ?Sized>(std::ptr::NonNull<T>);

impl<T: ?Sized> OwnedAllocation<T> {
    fn new(value: Box<T>) -> Self {
        Self(std::ptr::NonNull::new(Box::into_raw(value)).expect("Box pointers are non-null"))
    }

    unsafe fn as_ref(&self) -> &T {
        // SAFETY: the owner keeps storage live; callers must prevent mutation.
        unsafe { self.0.as_ref() }
    }
}

// SAFETY: ownership may move between threads for Send payloads. Heap operations
// are locked; dereferencing during collection additionally requires quiescence.
unsafe impl<T: ?Sized + Send> Send for OwnedAllocation<T> {}

impl<T: ?Sized> Drop for OwnedAllocation<T> {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of exactly one Box::into_raw result.
        unsafe { drop(Box::from_raw(self.0.as_ptr())) };
    }
}

static OPTIONAL_STORAGE: std::sync::LazyLock<std::sync::Mutex<OptionalStorage>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(OptionalStorage::default()));

/// Register an opaque host resource. It must not contain generated heap pointers.
pub fn managed_resource<T: std::any::Any + Send + Sync>(resource: T) -> Value {
    let resource = std::sync::Arc::new((0u8, resource));
    let pointer = std::sync::Arc::as_ptr(&resource) as u64;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.resources.insert(pointer, resource);
    storage.record_allocation(AllocationKind::Resource, pointer);
    Value { lo: pointer, hi: 0 }
}
/// Clone a typed opaque resource while its native root is live.
pub fn resource<T: std::any::Any + Clone>(value: Value) -> Option<T> {
    let resource = OPTIONAL_STORAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resources
        .get(&value.lo)?
        .clone();
    // User Clone implementations may allocate managed storage. Never invoke
    // them while holding the collector lock.
    resource
        .downcast_ref::<(u8, T)>()
        .map(|(_, value)| value.clone())
}

fn boxed_optional(value: Value) -> Value {
    let payload = OwnedAllocation::new(Box::new(value));
    let pointer = payload.0.as_ptr() as u64;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.values.insert(pointer, payload);
    storage.record_allocation(AllocationKind::Value, pointer);
    Value { lo: pointer, hi: 2 }
}

/// Owns both the string bytes and its optional payload until collection.
pub fn optional_string(bytes: Box<[u8]>) -> Value {
    boxed_optional(managed_string(bytes))
}

/// Construct the UTF-8-backed specialization of List[char].
/// Invalid UTF-8 must be rejected at external boundaries with `string_from_utf8`.
pub fn managed_string(bytes: Box<[u8]>) -> Value {
    character_list(
        String::from_utf8(bytes.into_vec()).expect("managed_string requires validated UTF-8"),
    )
}

pub fn string_from_utf8(bytes: &[u8]) -> Result<Value, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "string contains invalid UTF-8")?;
    Ok(character_list(text.to_owned()))
}

/// Construct the UTF-8 specialization of List[char], using the ordinary resource
/// registry and exactly the same scope transfer and retirement rules as Lists.
pub fn character_list(text: String) -> Value {
    let length = text.chars().count() as u64;
    let mut value = managed_resource(std::sync::Mutex::new(CharacterBuffer {
        text,
        cursor: (0, 0),
    }));
    value.hi = length;
    value
}

struct CharacterBuffer {
    text: String,
    // A decoding hint only: mutation resets it; indexing semantics never depend on it.
    cursor: (u64, usize),
}
impl CharacterBuffer {
    fn index(&mut self, index: u64) -> Option<(usize, char)> {
        let (scalar, byte) = if index >= self.cursor.0 {
            self.cursor
        } else {
            (0, 0)
        };
        let delta = usize::try_from(index - scalar).ok()?;
        let (offset, character) = self.text[byte..].char_indices().nth(delta)?;
        let start = byte + offset;
        self.cursor = (index + 1, start + character.len_utf8());
        Some((start, character))
    }
}
type CharacterStorage = (u8, std::sync::Mutex<CharacterBuffer>);
fn character_storage(value: Value) -> Result<std::sync::Arc<CharacterStorage>, String> {
    OPTIONAL_STORAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resources
        .get(&value.lo)
        .cloned()
        .and_then(|v| v.downcast::<CharacterStorage>().ok())
        .ok_or_else(|| "invalid List pointer".into())
}

/// Read UTF-8 without manufacturing a borrowed string with an unbounded lifetime.
pub fn with_characters<T>(value: Value, read: impl FnOnce(&str) -> T) -> Result<T, String> {
    if value.lo == 0 && value.hi == 0 {
        return Ok(read(""));
    }
    let storage = character_storage(value)?;
    let text = storage.1.lock().unwrap_or_else(|e| e.into_inner());
    Ok(read(&text.text))
}

fn character_operation(op: u32, a: Value, b: Value, c: Value) -> Result<Value, String> {
    use unicode_segmentation::UnicodeSegmentation;
    let number = |n: usize| Value {
        lo: n as u64,
        hi: 0,
    };
    match op {
        19 => {
            if a.hi == 0 {
                return string_from_utf8(&[]);
            }
            if a.lo == 0 {
                return Err("invalid UTF-8 input pointer".into());
            }
            // SAFETY: this operation is reserved for compiler-emitted readable UTF-8 data.
            string_from_utf8(unsafe {
                std::slice::from_raw_parts(a.lo as *const u8, a.hi as usize)
            })
        }
        20 => {
            let capacity = usize::try_from(a.lo)
                .ok()
                .and_then(|n| n.checked_mul(4))
                .ok_or("character List capacity overflow")?;
            Ok(character_list(String::with_capacity(capacity)))
        }
        21 => {
            let scalar = scalar(b)?;
            let storage = character_storage(a)?;
            storage
                .1
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .text
                .push(scalar);
            Ok(Value { hi: a.hi + 1, ..a })
        }
        22 => with_characters(a, |s| character_list(s.to_owned())),
        14 => with_characters(a, |_| number(a.hi as usize)),
        15 => {
            let storage = character_storage(a)?;
            let mut buffer = storage.1.lock().unwrap_or_else(|e| e.into_inner());
            buffer
                .index(b.lo)
                .map(|(_, c)| Value {
                    lo: c as u32 as u64,
                    hi: 0,
                })
                .ok_or_else(|| format!("List index {} is out of bounds for length {}", b.lo, a.hi))
        }
        16 => with_characters(a, |s| number(s.len())),
        17 => with_characters(a, |s| number(s.graphemes(true).count())),
        18 => {
            let scalar = scalar(c)?;
            let storage = character_storage(a)?;
            let mut text = storage.1.lock().unwrap_or_else(|e| e.into_inner());
            let (start, old) = text.index(b.lo).ok_or_else(|| {
                format!("List index {} is out of bounds for length {}", b.lo, a.hi)
            })?;
            text.text.replace_range(
                start..start + old.len_utf8(),
                scalar.encode_utf8(&mut [0; 4]),
            );
            text.cursor = (0, 0);
            Ok(a)
        }
        0 | 7..=12 => {
            // Lock in address order, including self-comparison, to prevent deadlock.
            if a.lo == 0 && a.hi == 0 {
                return with_characters(b, |right| character_binary(op, "", right));
            }
            if b.lo == 0 && b.hi == 0 {
                return with_characters(a, |left| character_binary(op, left, ""));
            }
            let left = character_storage(a)?;
            let right = character_storage(b)?;
            if a.lo == b.lo {
                let text = left.1.lock().unwrap_or_else(|e| e.into_inner());
                return Ok(character_binary(op, &text.text, &text.text));
            }
            let (first, second) = if a.lo < b.lo {
                (&left, &right)
            } else {
                (&right, &left)
            };
            let first = first.1.lock().unwrap_or_else(|e| e.into_inner());
            let second = second.1.lock().unwrap_or_else(|e| e.into_inner());
            Ok(if a.lo < b.lo {
                character_binary(op, &first.text, &second.text)
            } else {
                character_binary(op, &second.text, &first.text)
            })
        }
        _ => Err("invalid character List operation".into()),
    }
}

fn character_binary(op: u32, left: &str, right: &str) -> Value {
    if op == 0 {
        let mut text = String::with_capacity(left.len() + right.len());
        text.push_str(left);
        text.push_str(right);
        return character_list(text);
    }
    let order = left.cmp(right);
    Value {
        lo: match op {
            7 => order.is_eq(),
            8 => order.is_ne(),
            9 => order.is_lt(),
            10 => order.is_le(),
            11 => order.is_gt(),
            _ => order.is_ge(),
        } as u64,
        hi: 0,
    }
}

/// Validate the complete 32-bit Unicode scalar payload, including its tag word.
pub fn scalar(value: Value) -> Result<char, String> {
    if value.hi != 0 {
        return Err("invalid Unicode Scalar Value".into());
    }
    u32::try_from(value.lo)
        .ok()
        .and_then(char::from_u32)
        .ok_or_else(|| "invalid Unicode Scalar Value".into())
}

fn list_values(value: Value) -> Result<&'static [Value], String> {
    if value.hi == 0 {
        return Ok(&[]);
    }
    if value.lo == 0 {
        return Err("invalid List pointer".into());
    }
    let length = usize::try_from(value.hi).map_err(|_| "List length exceeds address space")?;
    // SAFETY: native Values are live compiler-checked aggregates at this boundary.
    Ok(unsafe { std::slice::from_raw_parts(value.lo as *const Value, length) })
}

fn list_operation(op: u32, inner: u32, a: Value, b: Value, c: Value) -> Result<Value, String> {
    if inner == Type::CHAR_ID {
        return character_operation(op, a, b, c);
    }
    let ty = Type::from_id(inner).ok_or("invalid List element type")?;
    let left = list_values(a)?;
    if op == 14 {
        return Ok(Value {
            lo: left.len() as u64,
            hi: 0,
        });
    }
    let right = list_values(b)?;
    if matches!(op, 7 | 8) {
        let mut equal = left.len() == right.len();
        if equal {
            for (a, b) in left.iter().zip(right) {
                if operation(7, ty, *a, *b, Value::default())?.lo == 0 {
                    equal = false;
                    break;
                }
            }
        }
        return Ok(Value {
            lo: (if op == 7 { equal } else { !equal }) as u64,
            hi: 0,
        });
    }
    Err("invalid List operation".into())
}

/// Owns aggregate storage so collection can follow optional values in fields.
pub fn managed_object(fields: Box<[Value]>) -> *mut Value {
    let fields = OwnedAllocation::new(fields);
    let pointer = fields.0.as_ptr() as *mut Value;
    let mut storage = OPTIONAL_STORAGE.lock().unwrap_or_else(|e| e.into_inner());
    storage.objects.insert(pointer as u64, fields);
    storage.record_allocation(AllocationKind::Object, pointer as u64);
    pointer
}

pub fn convert(value: Value, from: Type, to: Type) -> Result<Value, String> {
    if from == to {
        return Ok(value);
    }
    if let Type::Optional(inner) = to {
        if from == Type::None {
            return Ok(Value::default());
        }
        if from.id() == inner {
            if matches!(from, Type::Class(_)) {
                capture_owned_class(value.lo);
            } else if matches!(from, Type::List(_) | Type::Enum(_)) {
                // SAFETY: conversion receives a live checked native List.
                unsafe { capture_owned_value(value, from) };
            }
            if from.wide_optional_value() {
                return Ok(boxed_optional(value));
            }
            return Ok(Value {
                lo: value.lo,
                hi: 1,
            });
        }
    }
    if to == Type::Char && from.integer() {
        let value = Value {
            lo: u64::try_from(value.integer(from)).map_err(|_| "invalid Unicode Scalar Value")?,
            hi: 0,
        };
        scalar(value)?;
        return Ok(value);
    }
    if from == Type::Char && to.integer() {
        return integer(scalar(value)? as u32 as i128, to);
    }
    if from.integer() && to.integer() {
        return integer(value.integer(from), to);
    }
    if from.integer() && to.floating() {
        return literal(&value.integer(from).to_string(), to);
    }
    if from.floating() && to.floating() {
        return match (from, to) {
            (Type::F32, Type::F64) => float_convert::<Single, Double>(value),
            (Type::F32, Type::F128) => float_convert::<Single, Quad>(value),
            (Type::F64, Type::F32) => float_convert::<Double, Single>(value),
            (Type::F64, Type::F128) => float_convert::<Double, Quad>(value),
            (Type::F128, Type::F32) => float_convert::<Quad, Single>(value),
            (Type::F128, Type::F64) => float_convert::<Quad, Double>(value),
            _ => unreachable!(),
        };
    }
    Err(format!("cannot convert {from} to {to}"))
}
fn float_convert<F: Float + FloatConvert<T>, T: Float>(value: Value) -> Result<Value, String> {
    let result = F::from_bits(value.bits()).convert(&mut false);
    if result
        .status
        .intersects(Status::OVERFLOW | Status::INVALID_OP)
    {
        return Err("floating-point conversion overflow".into());
    }
    Ok(Value::from_bits(result.value.to_bits()))
}
pub fn display(value: Value, ty: Type) -> Result<String, String> {
    // Keep the specialized scalar conversions; formatting through `Write` is
    // useful for a shared list buffer but slower for a standalone number.
    if ty.integer() {
        return Ok(value.integer(ty).to_string());
    }
    match ty {
        Type::F32 => return Ok(f32::from_bits(value.lo as u32).to_string()),
        Type::F64 => return Ok(f64::from_bits(value.lo).to_string()),
        Type::F128 => return Ok(Quad::from_bits(value.bits()).to_string()),
        _ => {}
    }
    let mut output = String::new();
    display_into(value, ty, &mut output)?;
    Ok(output)
}

fn display_into(value: Value, ty: Type, output: &mut String) -> Result<(), String> {
    use std::fmt::Write;

    if ty.integer() {
        write!(output, "{}", value.integer(ty)).unwrap();
        return Ok(());
    }
    match ty {
        Type::F32 => write!(output, "{}", f32::from_bits(value.lo as u32)).unwrap(),
        Type::F64 => write!(output, "{}", f64::from_bits(value.lo)).unwrap(),
        Type::F128 => write!(output, "{}", Quad::from_bits(value.bits())).unwrap(),
        Type::Char => output.push(scalar(value)?),
        Type::Bool => output.push_str(if value.lo == 0 { "false" } else { "true" }),
        Type::None => output.push_str("None"),
        Type::Enum(id) => {
            let layout = OPTIONAL_STORAGE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .enum_layouts
                .get(&id)
                .cloned();
            if let Some(layout) = layout {
                let fields = layout
                    .get(value.hi as usize)
                    .ok_or("invalid enum discriminant")?;
                if value.lo == 0 {
                    return Err("invalid enum payload pointer".into());
                }
                write!(output, "enum#{id}.{}", value.hi).unwrap();
                if !fields.is_empty() {
                    output.push('(');
                    for (index, ty) in fields.iter().enumerate() {
                        if index != 0 {
                            output.push_str(", ");
                        }
                        // SAFETY: checked enum values point to live arrays with this layout.
                        display_into(
                            unsafe { *(value.lo as *const Value).add(index) },
                            *ty,
                            output,
                        )?;
                    }
                    output.push(')');
                }
            } else {
                write!(output, "{}", value.lo).unwrap();
            }
        }
        Type::Class(_) => output.push_str("<object>"),
        Type::List(Type::CHAR_ID) => {
            with_characters(value, |text| output.push_str(text))?;
        }
        Type::List(inner) => {
            let inner = Type::from_id(inner).ok_or("invalid List element type")?;
            let values = list_values(value)?;
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index != 0 {
                    output.push_str(", ");
                }
                display_into(*value, inner, output)?;
            }
            output.push(']');
        }
        Type::Optional(inner) => {
            if value.hi == 0 {
                output.push_str("None");
            } else {
                let inner = Type::from_id(inner).ok_or("invalid optional type")?;
                let value = if value.hi == 2 {
                    if value.lo == 0 {
                        return Err("invalid boxed optional value".into());
                    }
                    unsafe { *(value.lo as *const Value) }
                } else {
                    Value {
                        lo: value.lo,
                        hi: 0,
                    }
                };
                display_into(value, inner, output)?;
            }
        }
        Type::Offset(_) => output.push_str("<offset>"),
        Type::Task(_) => output.push_str("<task>"),
        Type::Actor(_) => output.push_str("<actor>"),
        Type::Channel(_) => output.push_str("<channel>"),
        _ => unreachable!("integer values are handled before the type match"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_poll_does_not_wait_for_the_heap_lock() {
        let storage = OPTIONAL_STORAGE.lock().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let polling = std::thread::spawn(move || sender.send(optional_collection_due()).unwrap());
        let observed = receiver.recv_timeout(std::time::Duration::from_secs(1));
        drop(storage);
        polling.join().unwrap();
        assert!(
            observed.is_ok(),
            "a safepoint poll must not acquire the heap lock"
        );
    }

    #[test]
    fn integer_remainder_handles_signs_and_zero() {
        let value = |number| integer(number, Type::I32).unwrap();
        assert_eq!(
            operation(13, Type::I32, value(17), value(5), Value::default())
                .unwrap()
                .integer(Type::I32),
            2
        );
        assert_eq!(
            operation(13, Type::I32, value(-17), value(5), Value::default())
                .unwrap()
                .integer(Type::I32),
            -2
        );
        assert!(operation(13, Type::I32, value(1), value(0), Value::default()).is_err());
    }

    #[test]
    fn optional_values_distinguish_none_from_zero() {
        let optional = Type::Optional(Type::I32.id());
        assert_eq!(Type::from_id(optional.id()), Some(optional));
        let none = convert(Value::default(), Type::None, optional).unwrap();
        let zero = convert(integer(0, Type::I32).unwrap(), Type::I32, optional).unwrap();
        assert_ne!(none, zero);
        assert_eq!(display(none, optional).unwrap(), "None");
        assert_eq!(display(zero, optional).unwrap(), "0");
    }

    #[test]
    fn recursive_type_ids_preserve_every_wrapper() {
        let nested = Type::Optional(Type::List(Type::List(Type::I32.id()).id()).id());
        assert_eq!(Type::from_id(nested.id()), Some(nested));
        let Type::Optional(list) = Type::from_id(nested.id()).unwrap() else {
            panic!()
        };
        let Type::List(inner_list) = Type::from_id(list).unwrap() else {
            panic!()
        };
        assert_eq!(Type::from_id(inner_list), Some(Type::List(Type::I32.id())));
    }
}

pub mod random;
