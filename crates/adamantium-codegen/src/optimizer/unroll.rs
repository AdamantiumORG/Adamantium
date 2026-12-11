use super::*;

pub(super) fn unroll(function: &mut Function) {
    let mut budget = 128;
    unroll_block(&mut function.instructions, &mut budget);
}

fn unroll_block(block: &mut Vec<Instruction>, budget: &mut usize) {
    let mut output = Vec::with_capacity(block.len());
    for mut statement in std::mem::take(block) {
        if let Instruction::For(slot, start, end, body, adamantium_ir::typed::RangeEnd::Exclusive) =
            &statement
            && let Some(expanded) = expand(*slot, start, end, body, budget)
        {
            output.extend(expanded);
            continue;
        }
        match &mut statement {
            Instruction::If(_, yes, no) => {
                unroll_block(yes, budget);
                unroll_block(no, budget);
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => unroll_block(body, budget),
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    unroll_block(body, budget);
                }
                if let Some(body) = fallback {
                    unroll_block(body, budget);
                }
            }
            _ => {}
        }
        output.push(statement);
    }
    *block = output;
}

fn expand(
    slot: usize,
    start: &Expression,
    end: &Expression,
    body: &[Instruction],
    budget: &mut usize,
) -> Option<Vec<Instruction>> {
    if !start.ty.integer() || start.ty != end.ty {
        return None;
    }
    let first = constant(start)?.integer(start.ty);
    let end_value = constant(end)?.integer(end.ty);
    let trips = usize::try_from(end_value - first).ok()?;
    if trips > 4 {
        return None;
    }
    let mut cost = 1usize;
    for instruction in body {
        let expression = match instruction {
            Instruction::Assign(destination, expression) if *destination != slot => expression,
            Instruction::Print(expression, _) => expression,
            // No heap values, calls, addresses, transfers or error-catching
            // regions: neither GC safepoints nor dynamic loop control may move.
            _ => return None,
        };
        cost = cost.checked_add(inline::scalar_cost(expression)?)?;
    }
    let expansion = cost.checked_mul(trips.max(1))?;
    if expansion > 32 || expansion > *budget {
        return None;
    }
    let mut result = Vec::new();
    for step in 0..=trips {
        result.push(Instruction::Assign(
            slot,
            Expression {
                ty: start.ty,
                kind: Kind::Constant(types::integer(first + step as i128, start.ty).ok()?),
            },
        ));
        if step != trips {
            result.extend(body.iter().cloned());
        }
    }
    *budget -= expansion;
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value(lo: u64) -> Expression {
        Expression {
            ty: Type::I32,
            kind: Kind::Constant(Value { lo, hi: 0 }),
        }
    }
    #[test]
    fn excludes_induction_writes_control_transfers_and_calls() {
        for body in [
            vec![Instruction::Assign(0, value(1))],
            vec![Instruction::Break],
            vec![Instruction::Call(Expression {
                ty: Type::None,
                kind: Kind::Call("effect".into(), vec![]),
            })],
        ] {
            assert!(expand(0, &value(0), &value(3), &body, &mut 128).is_none());
        }
        assert!(expand(0, &value(0), &value(100), &[], &mut 128).is_none());
    }
    #[test]
    fn empty_range_still_initializes_its_slot() {
        let result = expand(0, &value(3), &value(3), &[], &mut 128).unwrap();
        assert_eq!(result.len(), 1);
        assert!(
            matches!(&result[0], Instruction::Assign(0, e) if constant(e).is_some_and(|v| v.lo==3))
        );
    }
}
