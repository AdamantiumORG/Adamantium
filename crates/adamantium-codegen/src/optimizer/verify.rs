use super::*;
use crate::typed::visit::{Visitor, visit_block};

pub(super) fn verify(program: &Program, entry: &str) -> Result<(), String> {
    let calls = program
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f.parameters))
        .collect::<HashMap<_, _>>();
    for (id, class) in program.classes.iter().enumerate() {
        if let Some(hook) = &class.remove_hook {
            let Some(function) = program.functions.iter().find(|f| f.name == *hook) else {
                return Err(format!(
                    "class '{}' has a missing removal hook '{hook}'",
                    class.name
                ));
            };
            if function.parameters != 1
                || function.result.is_some()
                || function.types.first() != Some(&Type::Class(id as u32))
            {
                return Err(format!(
                    "class '{}' has an invalid removal hook signature",
                    class.name
                ));
            }
        }
    }
    let mut names = HashSet::new();
    for function in &program.functions {
        if !names.insert(&function.name) {
            return Err(format!("duplicate function '{}'", function.name));
        }
        if function.parameters > function.types.len()
            || function.parameter_names.len() != function.parameters
        {
            return Err(format!("invalid parameter layout in '{}'", function.name));
        }
        let mut verifier = Verifier {
            function,
            calls: &calls,
            packages: &program.package_functions,
            error: None,
            loop_depth: 0,
        };
        if let Some(slot) = function.result {
            verifier.slot(slot, None);
        }
        visit_block(&function.instructions, &mut verifier);
        if let Some(error) = verifier.error {
            return Err(format!("function '{}': {error}", function.name));
        }
    }
    if !names.contains(&entry.to_string()) {
        return Err(format!("entry function '{entry}' is missing"));
    }
    Ok(())
}

struct Verifier<'a> {
    function: &'a Function,
    calls: &'a HashMap<&'a str, usize>,
    packages: &'a HashMap<String, crate::typed::PackageFunction>,
    error: Option<String>,
    loop_depth: usize,
}
impl Verifier<'_> {
    fn fail(&mut self, message: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(message.into());
        }
    }
    fn call(&mut self, name: &str, arguments: usize) {
        if name.starts_with("$async.") || self.packages.contains_key(name) {
            return;
        }
        let expected = if let Some((op, _)) = adamantium_types::random::decode(name) {
            Some(match op {
                1100 | 1102 => 0,
                1103 | 1104 => 1,
                _ => 2,
            })
        } else if name == "$input" {
            Some(1)
        } else {
            self.calls.get(name).copied()
        };
        match expected {
            None => self.fail(format!("call target '{name}' is missing")),
            Some(expected) if expected != arguments => self.fail(format!(
                "call to '{name}' has {arguments} arguments, expected {expected}"
            )),
            _ => {}
        }
    }
    fn slot(&mut self, slot: usize, ty: Option<Type>) {
        match self.function.types.get(slot) {
            None => self.fail(format!("local slot {slot} is out of range")),
            Some(actual) if ty.is_some_and(|ty| ty != *actual) => {
                self.fail(format!("local slot {slot} has inconsistent type"))
            }
            _ => {}
        }
    }
}
impl Visitor for Verifier<'_> {
    fn statement(&mut self, statement: &Instruction) {
        match statement {
            Instruction::Assign(slot, e) => self.slot(*slot, Some(e.ty)),
            Instruction::Disconnect(slot, destination) => {
                self.slot(*slot, None);
                self.slot(*destination, None);
            }
            Instruction::Move(dst, src) => {
                self.slot(*dst, None);
                self.slot(*src, self.function.types.get(*dst).copied());
                if dst == src {
                    self.fail("storage transfer requires distinct source and destination");
                }
            }
            Instruction::Release(slot) => self.slot(*slot, None),
            Instruction::Clamp(slot, a, b) => {
                self.slot(*slot, Some(a.ty));
                self.slot(*slot, Some(b.ty));
            }
            Instruction::For(slot, a, b, _, _) => {
                self.slot(*slot, Some(a.ty));
                self.slot(*slot, Some(b.ty));
                self.loop_depth += 1;
            }
            Instruction::ForEach(slot, _, _) => {
                self.slot(*slot, None);
                self.loop_depth += 1;
            }
            Instruction::Loop(_) => self.loop_depth += 1,
            Instruction::While(e, _) | Instruction::Until(e, _) => {
                if e.ty != Type::Bool {
                    self.fail("loop condition is not bool");
                }
                self.loop_depth += 1;
            }
            Instruction::If(e, _, _) if e.ty != Type::Bool => {
                self.fail("branch condition is not bool")
            }
            Instruction::Break | Instruction::Continue if self.loop_depth == 0 => {
                self.fail("loop transfer outside loop")
            }
            _ => {}
        }
    }
    fn leave_statement(&mut self, statement: &Instruction) {
        if matches!(
            statement,
            Instruction::For(..)
                | Instruction::ForEach(..)
                | Instruction::Loop(_)
                | Instruction::While(..)
                | Instruction::Until(..)
        ) {
            self.loop_depth -= 1;
        }
    }
    fn expression(&mut self, e: &Expression) {
        match &e.kind {
            Kind::Call(name, args) => self.call(name, args.len()),
            Kind::MethodCall(name, _, args) => self.call(name, args.len() + 1),
            Kind::Construct(_, _, Some(name)) => self.call(name, 1),
            Kind::Variable(slot) => self.slot(*slot, Some(e.ty)),
            Kind::Address(slot) => {
                self.slot(*slot, None);
                if let Some(ty) = self.function.types.get(*slot)
                    && e.ty != Type::Offset(ty.id())
                {
                    self.fail("address has inconsistent pointee type");
                }
            }
            Kind::Binary(_, a, b) if a.ty != b.ty || a.ty != e.ty => {
                self.fail("arithmetic operand types disagree")
            }
            Kind::Compare(_, a, b) if a.ty != b.ty || e.ty != Type::Bool => {
                self.fail("comparison operand types disagree")
            }
            Kind::Logical(_, a, b)
                if a.ty != Type::Bool || b.ty != Type::Bool || e.ty != Type::Bool =>
            {
                self.fail("logical operand is not bool")
            }
            Kind::Not(a) if a.ty != Type::Bool || e.ty != Type::Bool => {
                self.fail("not operand is not bool")
            }
            Kind::Test(_, _) if e.ty != Type::Bool => self.fail("value test result is not bool"),
            Kind::Negate(a) if a.ty != e.ty => self.fail("negation operand type disagrees"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn program(instructions: Vec<Instruction>) -> Program {
        Program {
            functions: vec![Function {
                name: "main".into(),
                parameters: 0,
                parameter_names: vec![],
                result: None,
                types: vec![Type::I32],
                instructions,
            }],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        }
    }
    #[test]
    fn rejects_invalid_slots_types_and_control_transfers() {
        for statement in [
            Instruction::Print(
                Expression {
                    ty: Type::I32,
                    kind: Kind::Variable(9),
                },
                true,
            ),
            Instruction::Assign(
                0,
                Expression {
                    ty: Type::Bool,
                    kind: Kind::Constant(Value::default()),
                },
            ),
            Instruction::Call(Expression {
                ty: Type::None,
                kind: Kind::Call("missing".into(), vec![]),
            }),
            Instruction::Break,
        ] {
            assert!(verify(&program(vec![statement]), "main").is_err());
        }
        assert!(verify(&program(vec![]), "missing").is_err());
    }
    #[test]
    fn accepts_nested_loop_transfer() {
        assert!(
            verify(
                &program(vec![Instruction::Loop(vec![Instruction::Break])]),
                "main"
            )
            .is_ok()
        );
    }
}
