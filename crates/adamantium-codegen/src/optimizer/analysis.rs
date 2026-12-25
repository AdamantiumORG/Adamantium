use super::*;
use crate::typed::visit::{Visitor, visit_block, visit_expression};

#[derive(Default)]
pub(super) struct Effects {
    pub written: HashSet<usize>,
    pub addressed: HashSet<usize>,
    pub indirect: bool,
}

impl Visitor for Effects {
    fn statement(&mut self, statement: &Instruction) {
        match statement {
            Instruction::Assign(slot, _)
            | Instruction::Clamp(slot, _, _)
            | Instruction::Disconnect(slot, _)
            | Instruction::Release(slot)
            | Instruction::For(slot, ..)
            | Instruction::ForEach(slot, ..) => {
                self.written.insert(*slot);
            }
            Instruction::Move(destination, source) => {
                self.written.extend([*destination, *source]);
            }
            Instruction::SetField(..) | Instruction::SetIndex(..) | Instruction::Remove(..) => {
                self.indirect = true
            }
            _ => {}
        }
    }
    fn expression(&mut self, expression: &Expression) {
        match &expression.kind {
            Kind::Address(slot) => {
                self.addressed.insert(*slot);
            }
            Kind::Call(..)
            | Kind::MethodCall(..)
            | Kind::Construct(..)
            | Kind::Collection(..)
            | Kind::Try(..) => self.indirect = true,
            _ => {}
        }
    }
}

pub(super) fn loop_constants(
    condition: Option<&Expression>,
    body: &[Instruction],
    constants: &mut HashMap<usize, (Type, Value)>,
) {
    let mut effects = Effects::default();
    visit_block(body, &mut effects);
    if let Some(condition) = condition {
        visit_expression(condition, &mut effects);
    }
    if effects.indirect {
        constants.clear();
    } else {
        constants
            .retain(|slot, _| !effects.written.contains(slot) && !effects.addressed.contains(slot));
    }
}
