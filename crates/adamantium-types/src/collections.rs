//! Shared compiler/runtime contracts for the bundled hash collections.
use crate::Type;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum CollectionOperation {
    Initialize = 100,
    Insert = 101,
    Get = 102,
    GetOr = 103,
    Contains = 104,
    Remove = 105,
    Length = 106,
    Clear = 107,
    Keys = 108,
    Values = 109,
    Clone = 110,
}

impl CollectionOperation {
    pub fn from_id(id: u32) -> Option<Self> {
        Some(match id {
            100 => Self::Initialize,
            101 => Self::Insert,
            102 => Self::Get,
            103 => Self::GetOr,
            104 => Self::Contains,
            105 => Self::Remove,
            106 => Self::Length,
            107 => Self::Clear,
            108 => Self::Keys,
            109 => Self::Values,
            110 => Self::Clone,
            _ => return None,
        })
    }
    pub fn builtin(name: &str) -> Option<Self> {
        Some(match name {
            "__collections_init" => Self::Initialize,
            "__collections_insert" => Self::Insert,
            "__collections_get" => Self::Get,
            "__collections_get_or" => Self::GetOr,
            "__collections_contains" => Self::Contains,
            "__collections_remove" => Self::Remove,
            "__collections_len" => Self::Length,
            "__collections_clear" => Self::Clear,
            "__collections_keys" => Self::Keys,
            "__collections_values" => Self::Values,
            _ => return None,
        })
    }
    pub fn arguments(self) -> usize {
        match self {
            Self::Insert | Self::GetOr => 3,
            Self::Get | Self::Contains | Self::Remove => 2,
            _ => 1,
        }
    }
}

/// The private field layout is shared with std/collections and the runtime.
pub fn collection_types(
    name: &str,
    fields: impl IntoIterator<Item = Type>,
) -> Option<(Type, Type)> {
    if !name.starts_with("admod__std__collections__HashMap__generic__")
        && !name.starts_with("admod__std__collections__HashSet__generic__")
    {
        return None;
    }
    let mut fields = fields.into_iter();
    let Type::List(key) = fields.next()? else {
        return None;
    };
    let Type::List(value) = fields.next()? else {
        return None;
    };
    if fields.next()? != Type::List(Type::U8.id())
        || fields.next()? != Type::U64
        || fields.next()? != Type::U64
        || fields.next().is_some()
    {
        return None;
    }
    Some((Type::from_id(key)?, Type::from_id(value)?))
}

pub fn hashable(ty: Type) -> bool {
    ty.integer()
        || matches!(
            ty,
            Type::List(Type::CHAR_ID) | Type::Char | Type::Bool | Type::Enum(_)
        )
}

pub fn supported_value(ty: Type) -> bool {
    match ty {
        Type::List(inner) | Type::Optional(inner) => {
            Type::from_id(inner).is_some_and(supported_value)
        }
        Type::Class(_) | Type::Offset(_) => false,
        _ => true,
    }
}
