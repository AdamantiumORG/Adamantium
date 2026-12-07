//! Standard random intrinsic names and runtime operation identifiers.
pub fn builtin(name: &str) -> Option<(u32, usize)> {
    Some(match name.strip_prefix("admod__std__random__")? {
        "random" => (1100, 0),
        "rng" => (1101, 2),
        "rng_bool" => (1102, 0),
        "choise" | "choice" => (1103, 1),
        "shuffle" => (1104, 1),
        "pick" => (1105, 2),
        _ => return None,
    })
}
pub fn decode(name: &str) -> Option<(u32, crate::Type)> {
    let (op, ty) = name.strip_prefix("$random.")?.split_once('.')?;
    Some((op.parse().ok()?, crate::Type::from_id(ty.parse().ok()?)?))
}
