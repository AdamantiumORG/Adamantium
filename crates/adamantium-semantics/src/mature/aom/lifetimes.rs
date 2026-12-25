//! Borrowed scalar offsets keep the caller's storage identity across calls.
//! This analysis does not promote stack storage or grant a mutable loan.
use super::{Expression, Function, Instruction, Kind, Type, visit};
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Origin {
    Parameter(usize),
    Local(usize),
    Unknown,
}

type Origins = HashSet<Origin>;
type Summaries = HashMap<String, Origins>;

#[derive(Clone, Eq, PartialEq)]
struct State {
    origins: Vec<Origins>,
    removed: HashSet<usize>,
}

fn origins(expression: &Expression, state: &State, summaries: &Summaries) -> Origins {
    match &expression.kind {
        Kind::Address(slot) => HashSet::from([Origin::Local(*slot)]),
        Kind::Variable(slot) => state.origins[*slot].clone(),
        Kind::Call(name, arguments) => summaries.get(name).map_or_else(
            || HashSet::from([Origin::Unknown]),
            |summary| {
                summary
                    .iter()
                    .flat_map(|origin| match *origin {
                        Origin::Parameter(index) => arguments.get(index).map_or_else(
                            || HashSet::from([Origin::Unknown]),
                            |argument| origins(argument, state, summaries),
                        ),
                        // A callee's local slot is never the caller's slot.
                        Origin::Local(_) | Origin::Unknown => HashSet::from([Origin::Unknown]),
                    })
                    .collect()
            },
        ),
        _ => HashSet::from([Origin::Unknown]),
    }
}

fn analyze(function: &Function, summaries: &Summaries, verify: bool) -> Result<Origins, String> {
    let mut nodes = vec![super::Node {
        statement: None,
        uses: HashSet::new(),
        definition: None,
        successors: Vec::new(),
    }];
    let entry = super::graph(&function.instructions, 0, None, &mut nodes, function.result);
    let mut statements = HashMap::new();
    super::index_statements(&function.instructions, &mut statements);
    let mut states = vec![None; nodes.len()];
    states[entry] = Some(State {
        origins: (0..function.types.len())
            .map(|slot| {
                HashSet::from([if slot < function.parameters {
                    Origin::Parameter(slot)
                } else {
                    Origin::Unknown
                }])
            })
            .collect(),
        removed: HashSet::new(),
    });
    let mut pending = VecDeque::from([entry]);
    let mut result = Origins::new();
    while let Some(id) = pending.pop_front() {
        let mut state = states[id].clone().expect("only reached nodes are queued");
        let node = &nodes[id];
        let statement = node.statement.map(|key| statements[&key]);
        if verify && let Some(statement) = statement {
            struct Check<'a> {
                state: &'a State,
                summaries: &'a Summaries,
                invalid: bool,
            }
            impl visit::Visitor for Check<'_> {
                fn expression(&mut self, expression: &Expression) {
                    if matches!(expression.ty, Type::Offset(_)) {
                        let sources = origins(expression, self.state, self.summaries);
                        self.invalid |= sources.is_empty()
                            || sources.iter().any(|origin| match origin {
                                Origin::Unknown => true,
                                Origin::Local(slot) => self.state.removed.contains(slot),
                                Origin::Parameter(_) => false,
                            });
                    }
                }
            }
            let mut check = Check {
                state: &state,
                summaries,
                invalid: false,
            };
            super::visit_inputs(statement, &mut check);
            if check.invalid {
                return Err(format!(
                    "{}: reference has an unknown or removed target across a function call",
                    function.name
                ));
            }
        }
        match statement {
            Some(Instruction::Assign(slot, value)) => {
                if matches!(value.ty, Type::Offset(_)) {
                    state.origins[*slot] = origins(value, &state, summaries);
                }
                state.removed.remove(slot);
            }
            Some(Instruction::Move(dst, src) | Instruction::Disconnect(dst, src)) => {
                state.origins[*dst] = state.origins[*src].clone();
                state.removed.remove(dst);
                if matches!(statement, Some(Instruction::Move(..))) {
                    state.removed.insert(*src);
                }
            }
            Some(
                Instruction::Remove(
                    Expression {
                        kind: Kind::Variable(slot),
                        ..
                    },
                    _,
                )
                | Instruction::Release(slot),
            ) => {
                state.removed.insert(*slot);
            }
            _ => {}
        }
        if (id == 0 || matches!(statement, Some(Instruction::Return)))
            && let Some(slot) = function
                .result
                .filter(|&slot| matches!(function.types[slot], Type::Offset(_)))
        {
            let returned = &state.origins[slot];
            if verify
                && (returned.is_empty()
                    || returned
                        .iter()
                        .any(|origin| !matches!(origin, Origin::Parameter(_))))
            {
                return Err(format!(
                    "{}: returned reference must borrow a live caller parameter; local or uninitialized storage cannot escape",
                    function.name
                ));
            }
            result.extend(returned);
        }
        for &successor in &node.successors {
            let changed = if let Some(previous) = &mut states[successor] {
                let old = previous.clone();
                for (previous, incoming) in previous.origins.iter_mut().zip(&state.origins) {
                    previous.extend(incoming);
                }
                previous.removed.extend(&state.removed);
                *previous != old
            } else {
                states[successor] = Some(state.clone());
                true
            };
            if changed {
                pending.push_back(successor);
            }
        }
    }
    Ok(result)
}

pub(super) fn validate(functions: &[Function]) -> Result<(), String> {
    let mut summaries = functions
        .iter()
        .map(|function| (function.name.clone(), Origins::new()))
        .collect::<Summaries>();
    // Monotone finite sets also cover mutually recursive forwarding helpers.
    loop {
        let mut changed = false;
        for function in functions {
            let incoming = analyze(function, &summaries, false)?;
            let summary = summaries
                .get_mut(&function.name)
                .expect("registered function");
            let previous = summary.len();
            summary.extend(incoming);
            changed |= previous != summary.len();
        }
        if !changed {
            break;
        }
    }
    for function in functions {
        if function
            .types
            .iter()
            .any(|ty| matches!(ty, Type::Offset(_)))
        {
            analyze(function, &summaries, true)?;
        }
    }
    Ok(())
}
