use super::*;

pub(super) trait Visitor {
    fn statement(&mut self, _statement: &Instruction) {}
    fn expression(&mut self, _expression: &Expression) {}
    fn leave_statement(&mut self, _statement: &Instruction) {}
}

pub(super) fn visit_block(block: &[Instruction], visitor: &mut impl Visitor) {
    for statement in block {
        visitor.statement(statement);
        match statement {
            Instruction::Assign(_, e)
            | Instruction::Remove(e, _)
            | Instruction::Print(e, _)
            | Instruction::Call(e)
            | Instruction::Message(e, _, _)
            | Instruction::Exit(Some(e)) => visit_expression(e, visitor),
            Instruction::Clamp(_, a, b) | Instruction::SetField(a, _, b, _) => {
                visit_expression(a, visitor);
                visit_expression(b, visitor);
            }
            Instruction::SetIndex(a, b, c, _) => {
                visit_expression(a, visitor);
                visit_expression(b, visitor);
                visit_expression(c, visitor);
            }
            Instruction::If(e, yes, no) => {
                visit_expression(e, visitor);
                visit_block(yes, visitor);
                visit_block(no, visitor);
            }
            Instruction::While(e, body)
            | Instruction::Until(e, body)
            | Instruction::ForEach(_, e, body) => {
                visit_expression(e, visitor);
                visit_block(body, visitor);
            }
            Instruction::Loop(body) => visit_block(body, visitor),
            Instruction::For(_, a, b, body) => {
                visit_expression(a, visitor);
                visit_expression(b, visitor);
                visit_block(body, visitor);
            }
            Instruction::Match(e, arms, fallback) => {
                visit_expression(e, visitor);
                for (pattern, body) in arms {
                    visit_expression(pattern, visitor);
                    visit_block(body, visitor);
                }
                if let Some(body) = fallback {
                    visit_block(body, visitor);
                }
            }
            Instruction::Noop
            | Instruction::Disconnect(..)
            | Instruction::Break
            | Instruction::Continue
            | Instruction::Return
            | Instruction::Exit(None) => {}
        }
        visitor.leave_statement(statement);
    }
}

pub(super) fn visit_expression(e: &Expression, visitor: &mut impl Visitor) {
    visitor.expression(e);
    match &e.kind {
        Kind::Negate(a)
        | Kind::Not(a)
        | Kind::Test(_, a)
        | Kind::Convert(a)
        | Kind::Unwrap(a, _)
        | Kind::StringLength(a, _)
        | Kind::Field(a, _)
        | Kind::Dereference(a) => visit_expression(a, visitor),
        Kind::Binary(_, a, b)
        | Kind::Compare(_, a, b)
        | Kind::Logical(_, a, b)
        | Kind::Index(a, b, _) => {
            visit_expression(a, visitor);
            visit_expression(b, visitor);
        }
        Kind::Call(_, args)
        | Kind::Construct(_, args, _)
        | Kind::Collection(_, _, _, args, _)
        | Kind::List(args) => {
            for arg in args {
                visit_expression(arg, visitor);
            }
        }
        Kind::MethodCall(_, object, args) => {
            visit_expression(object, visitor);
            for arg in args {
                visit_expression(arg, visitor);
            }
        }
        Kind::Try(body) => visit_block(body, visitor),
        Kind::Constant(_) | Kind::Variable(_) | Kind::Address(_) | Kind::String(_) => {}
    }
}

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
            | Instruction::For(slot, ..)
            | Instruction::ForEach(slot, ..) => {
                self.written.insert(*slot);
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
