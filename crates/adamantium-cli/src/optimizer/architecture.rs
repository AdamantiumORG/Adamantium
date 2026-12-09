//! Conservative structural analysis over checked IR, before backend lowering.
use super::*;
use crate::typed::visit::{Visitor, visit_block};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct FunctionReport {
    pub name: String,
    pub statements: usize,
    pub complexity: usize,
    pub nesting: usize,
    pub parameters: usize,
    pub calls: std::collections::BTreeSet<String>,
    pub predicates: usize,
    pub duplicates: usize,
    pub presentation: bool,
    pub mutation: bool,
    depth: usize,
    conditions: HashMap<String, usize>,
}

impl Visitor for FunctionReport {
    fn statement(&mut self, statement: &Instruction) {
        self.statements += 1;
        match statement {
            Instruction::If(e, ..) | Instruction::While(e, ..) | Instruction::Until(e, ..) => {
                self.complexity += 1;
                if let Some(predicate) = Predicate::analyze(e) {
                    self.predicates += 1;
                    let count = self.conditions.entry(predicate.key).or_default();
                    if *count > 0 {
                        self.duplicates += 1;
                    }
                    *count += 1;
                }
            }
            Instruction::For(..) | Instruction::ForEach(..) => self.complexity += 1,
            Instruction::Match(_, arms, _) => self.complexity += arms.len(),
            Instruction::Print(..) | Instruction::Message(..) => self.presentation = true,
            Instruction::Assign(..) | Instruction::SetField(..) | Instruction::SetIndex(..) => {
                self.mutation = true
            }
            _ => {}
        }
        if is_control(statement) {
            self.depth += 1;
            self.nesting = self.nesting.max(self.depth);
        }
    }
    fn leave_statement(&mut self, statement: &Instruction) {
        if is_control(statement) {
            self.depth -= 1;
        }
    }
    fn expression(&mut self, expression: &Expression) {
        match &expression.kind {
            Kind::Call(name, _) | Kind::MethodCall(name, _, _) => {
                self.calls.insert(name.clone());
            }
            Kind::Logical(..) => self.complexity += 1,
            _ => {}
        }
    }
}

fn is_control(statement: &Instruction) -> bool {
    matches!(
        statement,
        Instruction::If(..)
            | Instruction::While(..)
            | Instruction::Until(..)
            | Instruction::Loop(..)
            | Instruction::For(..)
            | Instruction::ForEach(..)
            | Instruction::Match(..)
    )
}

pub(crate) fn analyze(program: &Program) -> Vec<FunctionReport> {
    program
        .functions
        .iter()
        .map(|function| {
            let mut report = FunctionReport {
                name: function.name.clone(),
                parameters: function.parameters,
                complexity: 1,
                ..Default::default()
            };
            visit_block(&function.instructions, &mut report);
            report
        })
        .collect()
}

// Only total, allocation-free scalar expressions can cross a call boundary.
// In particular: no arithmetic (overflow), indexing, references, calls or Try.
struct Predicate {
    key: String,
    slots: BTreeMap<usize, Type>,
    decisions: usize,
}
impl Predicate {
    fn analyze(expression: &Expression) -> Option<Self> {
        if expression.ty != Type::Bool {
            return None;
        }
        let mut predicate = Self {
            key: String::new(),
            slots: BTreeMap::new(),
            decisions: 0,
        };
        predicate.record(expression)?;
        (predicate.slots.len() <= 3).then_some(predicate)
    }
    fn record(&mut self, expression: &Expression) -> Option<()> {
        use std::fmt::Write;
        if !matches!(
            expression.ty,
            Type::I8
                | Type::I16
                | Type::I32
                | Type::I64
                | Type::U8
                | Type::U16
                | Type::U32
                | Type::U64
                | Type::Bool
        ) {
            return None;
        }
        write!(self.key, "({:?}:", expression.ty).ok()?;
        match &expression.kind {
            Kind::Variable(slot) => {
                self.slots.insert(*slot, expression.ty);
                write!(self.key, "v{slot}").ok()?;
            }
            Kind::Constant(value) => {
                write!(self.key, "c{}:{}", value.lo, value.hi).ok()?;
            }
            Kind::Not(a) => {
                self.key.push('!');
                self.record(a)?;
            }
            Kind::Compare(op, a, b) => {
                self.decisions += 1;
                write!(self.key, "{op:?}").ok()?;
                self.record(a)?;
                self.record(b)?;
            }
            Kind::Logical(op, a, b) => {
                write!(self.key, "{op:?}").ok()?;
                self.record(a)?;
                self.record(b)?;
            }
            _ => return None,
        }
        self.key.push(')');
        Some(())
    }
}

/// Extract predicates after optimization, so constant folding and inlining do
/// not undo the structure. O0 remains the untransformed semantic baseline.
pub(super) fn extract(program: &mut Program) {
    let reports = analyze(program);
    let mut names: HashSet<String> = program.functions.iter().map(|f| f.name.clone()).collect();
    let mut extracted = Vec::new();
    for (function, report) in program.functions.iter_mut().zip(reports) {
        let mut shared = HashMap::new();
        conditions_mut(&mut function.instructions, &mut |expression| {
            let Some(predicate) = Predicate::analyze(expression) else {
                return;
            };
            let repeated = report.conditions.get(&predicate.key).copied().unwrap_or(0) > 1;
            if predicate.slots.is_empty() || predicate.decisions < if repeated { 2 } else { 3 } {
                return;
            }
            let name = shared
                .entry(predicate.key)
                .or_insert_with(|| {
                    let mut index = extracted.len();
                    let name = loop {
                        let candidate = format!("__architecture_predicate_{index}");
                        if names.insert(candidate.clone()) {
                            break candidate;
                        }
                        index += 1;
                    };
                    let slots: Vec<_> = predicate.slots.keys().copied().collect();
                    let mut body = expression.clone();
                    remap(&mut body, &slots);
                    let mut types: Vec<_> = predicate.slots.values().copied().collect();
                    let result = types.len();
                    types.push(Type::Bool);
                    extracted.push(Function {
                        name: name.clone(),
                        parameters: result,
                        result: Some(result),
                        types,
                        parameter_names: slots.iter().map(|slot| format!("value_{slot}")).collect(),
                        instructions: vec![Instruction::Assign(result, body), Instruction::Return],
                    });
                    name
                })
                .clone();
            expression.kind = Kind::Call(
                name,
                predicate
                    .slots
                    .into_iter()
                    .map(|(slot, ty)| Expression {
                        ty,
                        kind: Kind::Variable(slot),
                    })
                    .collect(),
            );
        });
    }
    program.functions.extend(extracted);
}

fn remap(expression: &mut Expression, slots: &[usize]) {
    match &mut expression.kind {
        Kind::Variable(slot) => *slot = slots.binary_search(slot).expect("analyzed predicate slot"),
        Kind::Not(a) => remap(a, slots),
        Kind::Compare(_, a, b) | Kind::Logical(_, a, b) => {
            remap(a, slots);
            remap(b, slots);
        }
        _ => {}
    }
}

fn conditions_mut(block: &mut [Instruction], visit: &mut impl FnMut(&mut Expression)) {
    for statement in block {
        match statement {
            Instruction::If(e, yes, no) => {
                visit(e);
                conditions_mut(yes, visit);
                conditions_mut(no, visit);
            }
            Instruction::While(e, body) | Instruction::Until(e, body) => {
                visit(e);
                conditions_mut(body, visit);
            }
            Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => conditions_mut(body, visit),
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    conditions_mut(body, visit);
                }
                if let Some(body) = fallback {
                    conditions_mut(body, visit);
                }
            }
            _ => {}
        }
    }
}

/// Render advisory findings; architecture findings never reject valid programs.
pub(crate) fn render(program: &Program) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for report in analyze(program) {
        writeln!(
            output,
            "{}: statements={}, complexity={}, nesting={}, parameters={}, repeated predicates={}",
            report.name,
            report.statements,
            report.complexity,
            report.nesting,
            report.parameters,
            report.duplicates
        )
        .unwrap();
        if !report.calls.is_empty() {
            writeln!(
                output,
                "  calls: {}",
                report.calls.into_iter().collect::<Vec<_>>().join(", ")
            )
            .unwrap();
        }
        if report.statements > 40 {
            output.push_str("  Consider extracting cohesive phases into functions.\n");
        }
        if report.complexity > 10 || report.nesting > 3 {
            output.push_str("  Simplify branching or extract named decisions.\n");
        }
        if report.parameters > 5 {
            output.push_str("  Consider grouping related parameters.\n");
        }
        if report.presentation && report.mutation {
            output.push_str(
                "  Separate processing from presentation where responsibilities differ.\n",
            );
        }
        if report.duplicates > 0 {
            output.push_str("  Reuse repeated validation predicates where their meaning agrees.\n");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(source: &str) -> Program {
        let parsed =
            crate::syntax::parse_modules_with_mode(&[(String::new(), source.into())], false)
                .unwrap();
        crate::typed::check(&parsed).unwrap()
    }

    #[test]
    fn reuses_duplicate_predicates_and_remaps_nonzero_slots() {
        let mut program = checked(
            "fun main(unused:int, n:int) { if n>0 && n<10 { print.newline(n); } if n>0 && n<10 { print.newline(0); } }",
        );
        let reports = analyze(&program);
        assert_eq!(reports[0].duplicates, 1);
        extract(&mut program);
        verify::verify(&program, "main").unwrap();
        assert_eq!(program.functions.len(), 2);
        let predicate = &program.functions[1];
        assert_eq!(predicate.parameters, 1);
        let Instruction::Assign(1, expression) = &predicate.instructions[0] else {
            panic!("expected result assignment");
        };
        let signature = Predicate::analyze(expression).unwrap();
        assert_eq!(signature.slots.keys().copied().collect::<Vec<_>>(), vec![0]);
        let mut calls = Vec::new();
        for statement in &program.functions[0].instructions {
            if let Instruction::If(
                Expression {
                    kind: Kind::Call(name, args),
                    ..
                },
                _,
                _,
            ) = statement
            {
                calls.push(name);
                assert!(matches!(args[0].kind, Kind::Variable(1)));
            }
        }
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], calls[1]);
        extract(&mut program);
        assert_eq!(program.functions.len(), 2, "extraction is idempotent");
    }

    #[test]
    fn avoids_trivial_effectful_fallible_and_owned_predicates() {
        for source in [
            "fun main(n:int) { if n>0 { print.newline(n); } }",
            "fun main(n:int) { if n>0 && n<10 { print.newline(n); } }",
            "fun positive(n:int) result:bool { print.newline(n); result=n>0; } fun main(n:int) { if positive(n) && n<10 && n!=5 { print.newline(n); } }",
            "fun main(n:int) { if n>0 && n<10 && (10/n)>1 { print.newline(n); } }",
            "fun main(text:string) { if text!=\"a\" && text!=\"b\" && text!=\"c\" { print.newline(text); } }",
            "fun main(n:int) { var xs=List[1]; if n>0 && n<10 && xs[n]>0 { print.newline(n); } }",
        ] {
            let mut program = checked(source);
            let original = program.functions.len();
            extract(&mut program);
            assert_eq!(program.functions.len(), original, "{source}");
            verify::verify(&program, "main").unwrap();
        }
    }

    #[test]
    fn reports_nested_complexity_and_dependency_without_modifying_ir() {
        let program = checked(
            "fun valid(n:int) result:bool { result=n>0; } fun main(n:int) { var i=n; while i>0 { if valid(i) { print.newline(i); } i=i-1; } }",
        );
        let report = analyze(&program).pop().unwrap();
        assert_eq!(report.complexity, 3);
        assert_eq!(report.nesting, 2);
        assert!(report.calls.contains("valid"));
        assert!(report.presentation && report.mutation);
        assert_eq!(program.functions.len(), 2);
    }

    #[test]
    fn synthetic_names_do_not_collide_with_existing_functions() {
        let mut program = checked(
            "fun occupied() result:None {} fun main(n:int) { if n>0 && n<10 && n!=5 { print.newline(n); } }",
        );
        program.functions[0].name = "__architecture_predicate_0".into();
        extract(&mut program);
        verify::verify(&program, "main").unwrap();
        assert_eq!(program.functions[2].name, "__architecture_predicate_1");
    }
}
