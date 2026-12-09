use super::*;
use crate::typed::visit::visit_block;
use analysis::Effects;

#[cfg(test)]
mod tests;

// Keys describe repeatable scalar computations. Heap reads, allocations, calls,
// conversions and floating-point operations deliberately have no key.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Constant(Type, u64, u64),
    Local(Type, usize, usize),
    Unary(Type, u32, Box<Key>),
    Binary(Type, u32, Box<Key>, Box<Key>),
}
impl Key {
    fn of(e: &Expression, writes: &HashMap<usize, usize>) -> Option<Self> {
        if !(e.ty.integer() || matches!(e.ty, Type::Bool | Type::Enum(_))) {
            return None;
        }
        Some(match &e.kind {
            Kind::Constant(v) => Self::Constant(e.ty, v.lo, v.hi),
            Kind::Variable(slot) => {
                Self::Local(e.ty, *slot, writes.get(slot).copied().unwrap_or(0))
            }
            Kind::Not(a) => Self::Unary(e.ty, 5, Box::new(Self::of(a, writes)?)),
            Kind::Negate(a) => Self::Unary(e.ty, 4, Box::new(Self::of(a, writes)?)),
            Kind::Binary(op, a, b) => Self::Binary(
                e.ty,
                arithmetic_code(*op),
                Box::new(Self::of(a, writes)?),
                Box::new(Self::of(b, writes)?),
            ),
            Kind::Compare(op, a, b) => Self::Binary(
                e.ty,
                comparison_code(*op),
                Box::new(Self::of(a, writes)?),
                Box::new(Self::of(b, writes)?),
            ),
            _ => return None,
        })
    }
    fn reads(&self, slot: usize) -> bool {
        match self {
            Self::Local(_, source, _) => *source == slot,
            Self::Unary(_, _, a) => a.reads(slot),
            Self::Binary(_, _, a, b) => a.reads(slot) || b.reads(slot),
            Self::Constant(..) => false,
        }
    }
}

pub(super) fn value_numbering(function: &mut Function) {
    number_block(&mut function.instructions);
}
fn number_block(block: &mut [Instruction]) {
    let mut values = HashMap::<Key, (usize, usize)>::new();
    let mut writes = HashMap::<usize, usize>::new();
    for (index, statement) in block.iter_mut().enumerate() {
        match statement {
            Instruction::Assign(slot, expression) => {
                let Some(key) = Key::of(expression, &writes) else {
                    values.clear();
                    continue;
                };
                if let Some(&(source, version)) = values.get(&key)
                    && writes.get(&source) == Some(&version)
                {
                    expression.kind = Kind::Variable(source);
                }
                // Zero denotes a slot's value on entry. Each write gets a
                // unique version, including self-writes, after reading the RHS.
                // Operand versions prevent stale keys matching; the result
                // version prevents reuse of an overwritten cached result.
                // This avoids scanning every cached expression on every write.
                let version = index + 1;
                writes.insert(*slot, version);
                // A self-write immediately makes its own operand version
                // unreachable. Do not retain a key that can never match again.
                if !key.reads(*slot) {
                    values.insert(key, (*slot, version));
                }
            }
            Instruction::If(_, yes, no) => {
                number_block(yes);
                number_block(no);
                values.clear();
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => {
                number_block(body);
                values.clear();
            }
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    number_block(body);
                }
                if let Some(body) = fallback {
                    number_block(body);
                }
                values.clear();
            }
            _ => values.clear(),
        }
    }
}

pub(super) fn dead_stores(function: &mut Function) {
    let mut effects = Effects::default();
    visit_block(&function.instructions, &mut effects);
    let mut live = effects.addressed.clone();
    if let Some(result) = function.result {
        live.insert(result);
    }
    eliminate(
        &mut function.instructions,
        &mut live,
        &effects.addressed,
        &function.types,
        function.result,
    );
}

fn eliminate(
    block: &mut Vec<Instruction>,
    live: &mut HashSet<usize>,
    addressed: &HashSet<usize>,
    types: &[Type],
    result: Option<usize>,
) {
    for statement in block.iter_mut().rev() {
        match statement {
            Instruction::Assign(slot, expression)
                if types[*slot].numeric() || matches!(types[*slot], Type::Bool | Type::Enum(_)) =>
            {
                if !live.contains(slot) && !addressed.contains(slot) {
                    if pure(expression) {
                        *statement = Instruction::Noop;
                    } else if let Instruction::Assign(_, expression) =
                        std::mem::replace(statement, Instruction::Noop)
                    {
                        *statement = Instruction::Call(expression);
                    }
                    collect_used_statement(statement, live);
                } else {
                    live.remove(slot);
                    collect_used_expression(expression, live);
                }
            }
            Instruction::If(condition, yes, no) => {
                let mut other = live.clone();
                eliminate(yes, live, addressed, types, result);
                eliminate(no, &mut other, addressed, types, result);
                live.extend(other);
                collect_used_expression(condition, live);
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => {
                // Every local may be carried by a back edge or observed on an
                // early exit. This is a conservative liveness boundary.
                let mut inner = (0..types.len()).collect();
                eliminate(body, &mut inner, addressed, types, result);
                live.extend(0..types.len());
            }
            Instruction::Return => {
                live.clear();
                live.extend(addressed);
                live.extend(result);
            }
            Instruction::Break | Instruction::Continue | Instruction::Match(..) => {
                live.extend(0..types.len());
            }
            _ => collect_used_statement(statement, live),
        }
        // Addresses can escape to calls; stores to these slots remain observable.
        live.extend(addressed);
    }
    block.retain(|s| !matches!(s, Instruction::Noop));
}
