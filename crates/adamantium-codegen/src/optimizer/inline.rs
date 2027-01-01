use super::*;

pub(super) fn scalar_leaves(program: &mut Program, entry: &str, limit: usize) {
    let mut calls = VecDeque::new();
    for function in &program.functions {
        collect_calls_block(&function.instructions, &mut calls);
    }
    let mut frequency = HashMap::<String, usize>::new();
    for call in calls {
        *frequency.entry(call).or_default() += 1;
    }
    let candidates = program
        .functions
        .iter()
        .filter_map(|function| {
            if function.name == entry {
                return None;
            }
            let result = function.result?;
            let (first, rest) = function.instructions.split_first()?;
            if !matches!(rest, [] | [Instruction::Return]) {
                return None;
            }
            let Instruction::Assign(slot, expression) = first else {
                return None;
            };
            let cost = scalar_cost(expression)?;
            let mut used = HashSet::new();
            collect_used_expression(expression, &mut used);
            if *slot != result
                || used.iter().any(|slot| *slot >= function.parameters)
                || cost > limit * 2
                || cost.saturating_mul(*frequency.get(&function.name).unwrap_or(&0)) > limit * 16
            {
                return None;
            }
            Some((
                function.name.clone(),
                (function.parameters, expression.clone()),
            ))
        })
        .collect::<HashMap<_, _>>();
    if candidates.is_empty() {
        return;
    }
    for function in &mut program.functions {
        rewrite_block(&mut function.instructions, &mut |expression| {
            let Kind::Call(name, args) = &expression.kind else {
                return;
            };
            let Some((parameters, body)) = candidates.get(name) else {
                return;
            };
            // Atomic scalar arguments have neither evaluation effects nor GC
            // lifetimes. Duplicating or omitting them preserves call semantics.
            if args.len() != *parameters
                || args.iter().any(|arg| {
                    !(arg.ty.integer() || arg.ty == Type::Bool)
                        || !matches!(arg.kind, Kind::Variable(_) | Kind::Constant(_))
                })
            {
                return;
            }
            let mut replacement = body.clone();
            rewrite_expression(&mut replacement, &mut |e| {
                if let Kind::Variable(slot) = e.kind {
                    *e = args[slot].clone();
                }
            });
            *expression = replacement;
        });
    }
}

pub(super) fn scalar_cost(e: &Expression) -> Option<usize> {
    if !(e.ty.integer() || e.ty == Type::Bool) {
        return None;
    }
    Some(match &e.kind {
        Kind::Constant(_) | Kind::Variable(_) => 1,
        Kind::Not(a) | Kind::Negate(a) => 1 + scalar_cost(a)?,
        Kind::Binary(_, a, b) | Kind::Compare(_, a, b) => 1 + scalar_cost(a)? + scalar_cost(b)?,
        _ => return None,
    })
}

fn rewrite_expression(e: &mut Expression, rewrite: &mut impl FnMut(&mut Expression)) {
    match &mut e.kind {
        Kind::Negate(a)
        | Kind::Not(a)
        | Kind::Test(_, a)
        | Kind::Convert(a)
        | Kind::Unwrap(a, _)
        | Kind::ListLength(a, _, _)
        | Kind::Field(a, _)
        | Kind::EnumField(a, _, _)
        | Kind::EnumTag(a)
        | Kind::Dereference(a) => rewrite_expression(a, rewrite),
        Kind::Binary(_, a, b)
        | Kind::Compare(_, a, b)
        | Kind::Logical(_, a, b)
        | Kind::Index(a, b, _) => {
            rewrite_expression(a, rewrite);
            rewrite_expression(b, rewrite);
        }
        Kind::Call(_, args)
        | Kind::Construct(_, args, _)
        | Kind::EnumConstruct(_, _, args)
        | Kind::Collection(_, _, _, args, _)
        | Kind::List(args) => {
            for arg in args {
                rewrite_expression(arg, rewrite);
            }
        }
        Kind::MethodCall(_, object, args) => {
            rewrite_expression(object, rewrite);
            for arg in args {
                rewrite_expression(arg, rewrite);
            }
        }
        Kind::Try(body) => rewrite_block(body, rewrite),
        Kind::Block(body, result, _) => {
            rewrite_block(body, rewrite);
            rewrite_expression(result, rewrite);
        }
        Kind::Switch(subject, _, arms, fallback) => {
            rewrite_expression(subject, rewrite);
            for (condition, bindings, guard, result) in arms {
                rewrite_expression(condition, rewrite);
                rewrite_block(bindings, rewrite);
                if let Some(guard) = guard {
                    rewrite_expression(guard, rewrite);
                }
                rewrite_expression(result, rewrite);
            }
            if let Some(fallback) = fallback {
                rewrite_expression(fallback, rewrite);
            }
        }
        Kind::Constant(_) | Kind::Variable(_) | Kind::Address(_) | Kind::String(_) => {}
    }
    rewrite(e);
}

fn rewrite_block(block: &mut [Instruction], rewrite: &mut impl FnMut(&mut Expression)) {
    for statement in block {
        match statement {
            Instruction::Assign(_, e)
            | Instruction::Remove(e, _)
            | Instruction::Print(e, _)
            | Instruction::Call(e)
            | Instruction::Message(e, _, _)
            | Instruction::Exit(Some(e)) => rewrite_expression(e, rewrite),
            Instruction::Clamp(_, a, b) | Instruction::SetField(a, _, b, _) => {
                rewrite_expression(a, rewrite);
                rewrite_expression(b, rewrite);
            }
            Instruction::SetIndex(a, b, c, _) => {
                rewrite_expression(a, rewrite);
                rewrite_expression(b, rewrite);
                rewrite_expression(c, rewrite);
            }
            Instruction::If(e, yes, no) => {
                rewrite_expression(e, rewrite);
                rewrite_block(yes, rewrite);
                rewrite_block(no, rewrite);
            }
            Instruction::While(e, body)
            | Instruction::Until(e, body)
            | Instruction::ForEach(_, e, body) => {
                rewrite_expression(e, rewrite);
                rewrite_block(body, rewrite);
            }
            Instruction::Loop(body) => rewrite_block(body, rewrite),
            Instruction::For(_, a, b, body, _) => {
                rewrite_expression(a, rewrite);
                rewrite_expression(b, rewrite);
                rewrite_block(body, rewrite);
            }
            Instruction::Match(e, arms, fallback) => {
                rewrite_expression(e, rewrite);
                for (pattern, body) in arms {
                    rewrite_expression(pattern, rewrite);
                    rewrite_block(body, rewrite);
                }
                if let Some(body) = fallback {
                    rewrite_block(body, rewrite);
                }
            }
            Instruction::Noop
            | Instruction::Disconnect(..)
            | Instruction::Move(..)
            | Instruction::Release(_)
            | Instruction::Break
            | Instruction::Continue
            | Instruction::Return
            | Instruction::Exit(None) => {}
        }
    }
}
