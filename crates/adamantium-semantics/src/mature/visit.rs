use super::{Expression, Instruction, Kind};

pub trait Visitor {
    fn statement(&mut self, _statement: &Instruction) {}
    fn expression(&mut self, _expression: &Expression) {}
    fn leave_statement(&mut self, _statement: &Instruction) {}
    fn leave_expression(&mut self, _expression: &Expression) {}
}

pub fn visit_block(block: &[Instruction], visitor: &mut impl Visitor) {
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
            Instruction::For(_, a, b, body, _) => {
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
            | Instruction::Move(..)
            | Instruction::Release(_)
            | Instruction::Break
            | Instruction::Continue
            | Instruction::Return
            | Instruction::Exit(None) => {}
        }
        visitor.leave_statement(statement);
    }
}

pub fn visit_expression(e: &Expression, visitor: &mut impl Visitor) {
    visitor.expression(e);
    match &e.kind {
        Kind::Negate(a)
        | Kind::Not(a)
        | Kind::Test(_, a)
        | Kind::Convert(a)
        | Kind::Unwrap(a, _)
        | Kind::ListLength(a, _, _)
        | Kind::Field(a, _)
        | Kind::EnumField(a, _, _)
        | Kind::EnumTag(a)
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
        | Kind::EnumConstruct(_, _, args)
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
        Kind::Block(body, result, _) => {
            visit_block(body, visitor);
            visit_expression(result, visitor);
        }
        Kind::Switch(subject, _, arms, fallback) => {
            visit_expression(subject, visitor);
            for (condition, bindings, guard, result) in arms {
                visit_expression(condition, visitor);
                visit_block(bindings, visitor);
                if let Some(guard) = guard {
                    visit_expression(guard, visitor);
                }
                visit_expression(result, visitor);
            }
            if let Some(fallback) = fallback {
                visit_expression(fallback, visitor);
            }
        }
        Kind::Constant(_) | Kind::Variable(_) | Kind::Address(_) | Kind::String(_) => {}
    }
    visitor.leave_expression(e);
}
