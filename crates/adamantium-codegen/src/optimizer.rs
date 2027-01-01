use adamantium_semantics::mature::comptime::{arithmetic_code, comparison_code};
mod analysis;
pub mod architecture;
mod dataflow;
mod inline;
mod unroll;
mod verify;

use std::collections::{HashMap, HashSet, VecDeque};

use crate::typed::visit::{Visitor, visit_block, visit_expression};
use crate::{
    typed::{Expression, Function, Instruction, Kind, Program},
    types::{self, Type, Value},
};
use adamantium_ir::typed::{ArithmeticOperator, LogicalOperator};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Level {
    O0,
    #[default]
    O1,
    O2,
    O3,
    Os,
    Oz,
}

impl Level {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "-O0" => Some(Self::O0),
            "-O1" => Some(Self::O1),
            "-O2" => Some(Self::O2),
            "-O3" => Some(Self::O3),
            "-Os" => Some(Self::Os),
            "-Oz" => Some(Self::Oz),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Pass {
    Inline,
    Unroll,
    Constants,
    ValueNumbering,
    DeadStores,
    UnusedLocals,
    Reachability,
}

impl Level {
    fn passes(self) -> &'static [Pass] {
        use Pass::*;
        match self {
            Self::O0 => &[],
            Self::O1 => &[Constants],
            Self::O3 => &[
                Inline,
                Unroll,
                Constants,
                ValueNumbering,
                DeadStores,
                UnusedLocals,
                Reachability,
            ],
            Self::O2 => &[
                Inline,
                Constants,
                ValueNumbering,
                DeadStores,
                UnusedLocals,
                Reachability,
            ],
            Self::Os | Self::Oz => &[
                Constants,
                ValueNumbering,
                DeadStores,
                UnusedLocals,
                Reachability,
            ],
        }
    }
}

pub fn optimize(program: Program, entry: &str, level: Level) -> Result<Program, String> {
    optimize_with_inlining(
        program,
        entry,
        level,
        matches!(level, Level::O2 | Level::O3),
    )
}

pub fn optimize_with_inlining(
    mut program: Program,
    entry: &str,
    level: Level,
    inlining: bool,
) -> Result<Program, String> {
    verify::verify(&program, entry).map_err(|e| format!("invalid optimizer input: {e}"))?;
    let extra_inline = inlining && level != Level::O0 && !level.passes().contains(&Pass::Inline);
    for pass in extra_inline
        .then_some(&Pass::Inline)
        .into_iter()
        .chain(level.passes().iter())
    {
        if *pass == Pass::Inline && !inlining {
            continue;
        }
        match pass {
            Pass::Inline => {
                inline_small_functions(&mut program, entry, if level == Level::O3 { 8 } else { 4 })
            }
            Pass::Unroll => {
                for function in &mut program.functions {
                    unroll::unroll(function);
                }
            }
            Pass::Constants => {
                for function in &mut program.functions {
                    optimize_block(&mut function.instructions, &mut HashMap::new());
                }
            }
            Pass::ValueNumbering => {
                for function in &mut program.functions {
                    dataflow::value_numbering(function);
                }
            }
            Pass::DeadStores => {
                for function in &mut program.functions {
                    dataflow::dead_stores(function);
                }
            }
            Pass::UnusedLocals => {
                for function in &mut program.functions {
                    remove_unused_locals(function);
                }
            }
            Pass::Reachability => remove_dead_functions(&mut program, entry),
        }
        verify::verify(&program, entry)
            .map_err(|e| format!("optimizer pass {pass:?} produced invalid IR: {e}"))?;
    }
    if level != Level::O0 {
        architecture::extract(&mut program);
        verify::verify(&program, entry)
            .map_err(|e| format!("architecture extraction produced invalid IR: {e}"))?;
    }
    Ok(program)
}

impl Level {
    pub fn is_aggressive(self) -> bool {
        matches!(self, Self::O2 | Self::O3 | Self::Os | Self::Oz)
    }

    pub fn optimizes_assembly(self) -> bool {
        self.is_aggressive()
    }
}

fn inline_small_functions(program: &mut Program, entry: &str, limit: usize) {
    inline::scalar_leaves(program, entry, limit);
    let candidates = program
        .functions
        .iter()
        .filter(|function| function.name != entry)
        .filter(|function| {
            function.parameters == 0
                && function
                    .result
                    .is_none_or(|slot| function.types.get(slot) == Some(&Type::None))
        })
        .filter_map(|function| {
            let body = function
                .instructions
                .iter()
                .take_while(|instruction| !matches!(instruction, Instruction::Return))
                // The frontend initializes the named None result. It has no
                // observable value and must not capture a caller's local slot.
                .filter(|instruction| !matches!(instruction,
                    Instruction::Assign(slot, Expression { ty: Type::None, kind: Kind::Constant(_) })
                    if Some(*slot) == function.result))
                .cloned()
                .collect::<Vec<_>>();
            (body.len() <= limit && body.iter().all(inline_safe_statement))
                .then(|| (function.name.clone(), body))
        })
        .collect::<HashMap<_, _>>();
    if candidates.is_empty() {
        return;
    }
    for function in &mut program.functions {
        let mut output = Vec::with_capacity(function.instructions.len());
        for instruction in std::mem::take(&mut function.instructions) {
            if let Instruction::Call(Expression {
                kind: Kind::Call(name, arguments),
                ..
            }) = &instruction
                && arguments.is_empty()
                && let Some(body) = candidates.get(name)
            {
                output.extend(body.iter().cloned());
            } else {
                output.push(instruction);
            }
        }
        function.instructions = output;
    }
}

fn inline_safe_statement(statement: &Instruction) -> bool {
    match statement {
        Instruction::Noop => true,
        Instruction::Print(expression, _) | Instruction::Message(expression, _, _) => {
            let mut used = HashSet::new();
            collect_used_expression(expression, &mut used);
            pure(expression) && used.is_empty()
        }
        Instruction::Return => true,
        Instruction::Assign(..)
        | Instruction::Disconnect(..)
        | Instruction::Move(..)
        | Instruction::Release(_)
        | Instruction::Remove(..)
        | Instruction::Clamp(..)
        | Instruction::SetField(..)
        | Instruction::SetIndex(..)
        | Instruction::If(..)
        | Instruction::While(..)
        | Instruction::Until(..)
        | Instruction::Loop(..)
        | Instruction::For(..)
        | Instruction::ForEach(..)
        | Instruction::Match(..)
        | Instruction::Break
        | Instruction::Continue
        | Instruction::Exit(_) => false,
        Instruction::Call(_) => false,
    }
}

fn remove_unused_locals(function: &mut Function) {
    let mut used = HashSet::new();
    if let Some(result) = function.result {
        used.insert(result);
    }
    collect_used_block(&function.instructions, &mut used);
    function.instructions = std::mem::take(&mut function.instructions)
        .into_iter()
        .filter_map(|statement| match statement {
            Instruction::Assign(slot, expression) if !used.contains(&slot) => {
                (!pure(&expression)).then_some(Instruction::Call(expression))
            }
            other => Some(other),
        })
        .collect();
}

// A folded branch must retain its reclamation boundary when it can create
// class/collection/resource values; destructor timing is observable.
fn lifecycle_scope(body: &[Instruction]) -> bool {
    fn owned(ty: Type) -> bool {
        match ty {
            Type::Class(_) | Type::List(_) | Type::Task(_) | Type::Actor(_) | Type::Channel(_) => {
                true
            }
            Type::Optional(inner) => Type::from_id(inner).is_some_and(owned),
            _ => false,
        }
    }
    struct Scope(bool);
    impl Visitor for Scope {
        fn expression(&mut self, e: &Expression) {
            self.0 |= owned(e.ty);
        }
    }
    let mut scope = Scope(false);
    visit_block(body, &mut scope);
    scope.0
}

fn optimize_block(block: &mut Vec<Instruction>, constants: &mut HashMap<usize, (Type, Value)>) {
    let mut output = Vec::with_capacity(block.len());
    for mut statement in std::mem::take(block) {
        optimize_statement(&mut statement, constants);
        match statement {
            Instruction::Noop => {}
            Instruction::If(condition, yes, _no)
                if boolean(&condition) == Some(true) && !lifecycle_scope(&yes) =>
            {
                output.extend(yes)
            }
            Instruction::If(condition, _yes, no)
                if boolean(&condition) == Some(false) && !lifecycle_scope(&no) =>
            {
                output.extend(no)
            }
            Instruction::While(ref condition, _) if boolean(condition) == Some(false) => {}
            Instruction::Until(ref condition, _) if boolean(condition) == Some(true) => {}
            other => {
                let terminal = matches!(
                    other,
                    Instruction::Return
                        | Instruction::Exit(_)
                        | Instruction::Break
                        | Instruction::Continue
                );
                output.push(other);
                if terminal {
                    break;
                }
            }
        }
        if output.last().is_some_and(|s| {
            matches!(
                s,
                Instruction::Return
                    | Instruction::Exit(_)
                    | Instruction::Break
                    | Instruction::Continue
            )
        }) {
            break;
        }
    }
    *block = output;
}

fn optimize_statement(statement: &mut Instruction, constants: &mut HashMap<usize, (Type, Value)>) {
    match statement {
        Instruction::Assign(slot, expression) => {
            optimize_expression(expression, constants);
            if let Kind::Constant(value) = expression.kind {
                constants.insert(*slot, (expression.ty, value));
            } else {
                constants.remove(slot);
            }
        }
        Instruction::Move(destination, source) => {
            constants.remove(destination);
            constants.remove(source);
        }
        Instruction::Disconnect(slot, _) | Instruction::Release(slot) => {
            constants.remove(slot);
        }
        Instruction::Remove(expression, _)
        | Instruction::Print(expression, _)
        | Instruction::Call(expression)
        | Instruction::Message(expression, _, _) => optimize_expression(expression, constants),
        Instruction::Clamp(slot, low, high) => {
            optimize_expression(low, constants);
            optimize_expression(high, constants);
            constants.remove(slot);
        }
        Instruction::SetField(object, _, value, _) => {
            optimize_expression(object, constants);
            optimize_expression(value, constants);
            constants.clear();
        }
        Instruction::SetIndex(list, index, value, _) => {
            optimize_expression(list, constants);
            optimize_expression(index, constants);
            optimize_expression(value, constants);
            constants.clear();
        }
        Instruction::If(condition, yes, no) => {
            optimize_expression(condition, constants);
            let mut yes_constants = constants.clone();
            let mut no_constants = constants.clone();
            optimize_block(yes, &mut yes_constants);
            optimize_block(no, &mut no_constants);
            match boolean(condition) {
                Some(true) => *constants = yes_constants,
                Some(false) => *constants = no_constants,
                None => {
                    yes_constants.retain(|slot, value| no_constants.get(slot) == Some(value));
                    *constants = yes_constants;
                }
            }
        }
        Instruction::While(condition, body) | Instruction::Until(condition, body) => {
            analysis::loop_constants(Some(condition), body, constants);
            optimize_expression(condition, constants);
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
        }
        Instruction::Loop(body) => {
            analysis::loop_constants(None, body, constants);
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
        }
        Instruction::For(slot, start, end, body, _) => {
            optimize_expression(start, constants);
            optimize_expression(end, constants);
            analysis::loop_constants(None, body, constants);
            constants.remove(slot);
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
            constants.clear();
        }
        Instruction::ForEach(slot, value, body) => {
            optimize_expression(value, constants);
            analysis::loop_constants(None, body, constants);
            constants.remove(slot);
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
            constants.clear();
        }
        Instruction::Match(value, branches, fallback) => {
            optimize_expression(value, constants);
            for (pattern, body) in branches {
                optimize_expression(pattern, constants);
                let mut inner = constants.clone();
                optimize_block(body, &mut inner);
            }
            if let Some(body) = fallback {
                let mut inner = constants.clone();
                optimize_block(body, &mut inner);
            }
            constants.clear();
        }
        Instruction::Exit(value) => {
            if let Some(value) = value {
                optimize_expression(value, constants);
            }
        }
        Instruction::Noop | Instruction::Break | Instruction::Continue | Instruction::Return => {}
    }
}

fn optimize_expression(expression: &mut Expression, constants: &mut HashMap<usize, (Type, Value)>) {
    if let Kind::Variable(slot) = expression.kind
        && let Some((ty, value)) = constants.get(&slot)
        && *ty == expression.ty
    {
        expression.kind = Kind::Constant(*value);
        return;
    }
    match &mut expression.kind {
        Kind::Negate(value)
        | Kind::Not(value)
        | Kind::Test(_, value)
        | Kind::Convert(value)
        | Kind::Dereference(value)
        | Kind::ListLength(value, _, _)
        | Kind::Field(value, _)
        | Kind::EnumField(value, _, _)
        | Kind::EnumTag(value)
        | Kind::Unwrap(value, _) => optimize_expression(value, constants),
        Kind::Binary(_, left, right)
        | Kind::Compare(_, left, right)
        | Kind::Logical(_, left, right)
        | Kind::Index(left, right, _) => {
            optimize_expression(left, constants);
            optimize_expression(right, constants);
        }
        Kind::Call(_, args)
        | Kind::Construct(_, args, _)
        | Kind::EnumConstruct(_, _, args)
        | Kind::Collection(_, _, _, args, _) => {
            for arg in args.iter() {
                invalidate_offset_argument(arg, constants);
            }
            for arg in args {
                optimize_expression(arg, constants);
            }
        }
        Kind::List(args) => {
            for arg in args {
                optimize_expression(arg, constants);
            }
        }
        Kind::MethodCall(_, object, args) => {
            invalidate_offset_argument(object, constants);
            for arg in args.iter() {
                invalidate_offset_argument(arg, constants);
            }
            optimize_expression(object, constants);
            for arg in args {
                optimize_expression(arg, constants);
            }
        }
        Kind::Try(body) => {
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
            constants.clear();
        }
        Kind::Block(body, result, _) => {
            let mut inner = constants.clone();
            optimize_block(body, &mut inner);
            optimize_expression(result, &mut inner);
            constants.clear();
        }
        Kind::Switch(subject, _, arms, fallback) => {
            optimize_expression(subject, constants);
            for (condition, bindings, guard, result) in arms {
                optimize_expression(condition, constants);
                let mut branch_constants = constants.clone();
                optimize_block(bindings, &mut branch_constants);
                if let Some(guard) = guard {
                    optimize_expression(guard, &mut branch_constants);
                }
                optimize_expression(result, &mut branch_constants);
            }
            if let Some(fallback) = fallback {
                optimize_expression(fallback, constants);
            }
            constants.clear();
        }
        Kind::Constant(_) | Kind::String(_) | Kind::Variable(_) | Kind::Address(_) => {}
    }
    fold(expression);
}

// Direct addresses identify the affected local. An indirect offset may alias
// any local, so no local constant is safe across that call.
fn invalidate_offset_argument(
    expression: &Expression,
    constants: &mut HashMap<usize, (Type, Value)>,
) {
    if matches!(expression.ty, Type::Offset(_)) {
        if let Kind::Address(slot) = expression.kind {
            constants.remove(&slot);
        } else {
            constants.clear();
        }
    }
}

fn fold(expression: &mut Expression) {
    let folded = match &expression.kind {
        Kind::Test(test, value) => constant(value).and_then(|constant| {
            use adamantium_ir::typed::ValueTest;
            let truth = match value.ty {
                Type::None => false,
                Type::Optional(_) if constant.hi == 0 => false,
                _ if *test == ValueTest::Present => true,
                Type::Bool => constant.lo != 0,
                Type::Optional(inner) => match Type::from_id(inner)? {
                    Type::Bool => constant.lo != 0,
                    Type::None => false,
                    Type::Optional(_) => return None,
                    _ => true,
                },
                _ => true,
            };
            Some(Value {
                lo: u64::from(truth),
                hi: 0,
            })
        }),
        Kind::Negate(value) => constant(value).and_then(|value| {
            types::operation(4, expression.ty, value, Value::default(), Value::default()).ok()
        }),
        Kind::Not(value) => constant(value).map(|value| Value {
            lo: u64::from(value.lo == 0),
            hi: 0,
        }),
        Kind::Binary(operator, left, right) => match (constant(left), constant(right)) {
            (Some(left), Some(right)) => types::operation(
                arithmetic_code(*operator),
                expression.ty,
                left,
                right,
                Value::default(),
            )
            .ok(),
            _ => None,
        },
        Kind::Compare(operator, left, right) => match (constant(left), constant(right)) {
            (Some(left_value), Some(right_value)) if left.ty != Type::List(Type::CHAR_ID) => {
                types::operation(
                    comparison_code(*operator),
                    left.ty,
                    left_value,
                    right_value,
                    Value::default(),
                )
                .ok()
            }
            _ => None,
        },
        Kind::Logical(operator, left, right) => match (boolean(left), boolean(right)) {
            (Some(left), Some(right)) => Some(Value {
                lo: match operator {
                    LogicalOperator::And => left && right,
                    LogicalOperator::Or => left || right,
                } as u64,
                hi: 0,
            }),
            _ => None,
        },
        Kind::Convert(value) if !matches!(expression.ty, Type::Optional(_)) => constant(value)
            .and_then(|constant| types::convert(constant, value.ty, expression.ty).ok()),
        _ => None,
    };
    if let Some(value) = folded {
        expression.kind = Kind::Constant(value);
    } else if let Kind::Binary(operator, left, right) = &expression.kind
        && expression.ty.integer()
        && let Some(kind) = simplify_arithmetic(*operator, left, right)
    {
        expression.kind = kind;
    }
}

fn constant(expression: &Expression) -> Option<Value> {
    if let Kind::Constant(value) = expression.kind {
        Some(value)
    } else {
        None
    }
}
fn boolean(expression: &Expression) -> Option<bool> {
    (expression.ty == Type::Bool)
        .then(|| constant(expression).map(|value| value.lo != 0))
        .flatten()
}
fn zero(expression: &Expression) -> bool {
    constant(expression).is_some_and(|value| value == Value::default())
}

fn simplify_arithmetic(
    operator: ArithmeticOperator,
    left: &Expression,
    right: &Expression,
) -> Option<Kind> {
    match operator {
        ArithmeticOperator::Add | ArithmeticOperator::Subtract if zero(right) => {
            Some(left.kind.clone())
        }
        ArithmeticOperator::Add if zero(left) => Some(right.kind.clone()),
        ArithmeticOperator::Multiply if constant(right).is_some_and(|v| v.lo == 1 && v.hi == 0) => {
            Some(left.kind.clone())
        }
        ArithmeticOperator::Multiply if constant(left).is_some_and(|v| v.lo == 1 && v.hi == 0) => {
            Some(right.kind.clone())
        }
        ArithmeticOperator::Divide if constant(right).is_some_and(|v| v.lo == 1 && v.hi == 0) => {
            Some(left.kind.clone())
        }
        _ => None,
    }
}

fn pure(expression: &Expression) -> bool {
    match &expression.kind {
        Kind::Constant(_) | Kind::String(_) | Kind::Variable(_) | Kind::Address(_) => true,
        Kind::Not(v) | Kind::Test(_, v) => pure(v),
        Kind::Logical(_, a, b) => pure(a) && pure(b),
        Kind::Negate(_)
        | Kind::Convert(_)
        | Kind::ListLength(_, _, _)
        | Kind::Field(_, _)
        | Kind::EnumField(_, _, _)
        | Kind::EnumTag(_)
        | Kind::Binary(_, _, _)
        | Kind::Compare(_, _, _)
        | Kind::List(_) => false,
        Kind::Call(_, _)
        | Kind::Collection(_, _, _, _, _)
        | Kind::Construct(_, _, _)
        | Kind::EnumConstruct(_, _, _)
        | Kind::MethodCall(_, _, _)
        | Kind::Switch(_, _, _, _)
        | Kind::Try(_)
        | Kind::Block(_, _, _)
        | Kind::Unwrap(_, _)
        | Kind::Index(_, _, _)
        | Kind::Dereference(_) => false,
    }
}

struct UsedSlots<'a>(&'a mut HashSet<usize>);

impl Visitor for UsedSlots<'_> {
    fn statement(&mut self, statement: &Instruction) {
        match statement {
            Instruction::Disconnect(a, b) | Instruction::Move(a, b) => self.0.extend([*a, *b]),
            Instruction::Release(slot) | Instruction::Clamp(slot, _, _) => {
                self.0.insert(*slot);
            }
            _ => {}
        }
    }

    fn expression(&mut self, expression: &Expression) {
        if let Kind::Variable(slot) | Kind::Address(slot) = &expression.kind {
            self.0.insert(*slot);
        }
    }
}

fn collect_used_expression(expression: &Expression, used: &mut HashSet<usize>) {
    visit_expression(expression, &mut UsedSlots(used));
}

fn collect_used_block(block: &[Instruction], used: &mut HashSet<usize>) {
    visit_block(block, &mut UsedSlots(used));
}

fn collect_used_statement(statement: &Instruction, used: &mut HashSet<usize>) {
    collect_used_block(std::slice::from_ref(statement), used);
}

fn remove_dead_functions(program: &mut Program, entry: &str) {
    let by_name = program
        .functions
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.clone(), i))
        .collect::<HashMap<_, _>>();
    let mut live = HashSet::new();
    let mut queue = VecDeque::from([entry.to_string()]);
    queue.extend(
        program
            .classes
            .iter()
            .filter_map(|class| class.remove_hook.clone()),
    );
    while let Some(name) = queue.pop_front() {
        if !live.insert(name.clone()) {
            continue;
        }
        if let Some(index) = by_name.get(&name) {
            collect_calls_block(&program.functions[*index].instructions, &mut queue);
        }
    }
    program
        .functions
        .retain(|function| live.contains(&function.name));
}

struct Calls<'a>(&'a mut VecDeque<String>);

impl Visitor for Calls<'_> {
    fn expression(&mut self, expression: &Expression) {
        match &expression.kind {
            Kind::Call(name, _) | Kind::Construct(_, _, Some(name)) => {
                self.0.push_back(
                    name.strip_prefix("$async.create.")
                        .or_else(|| name.strip_prefix("$async.listen."))
                        .unwrap_or(name)
                        .to_owned(),
                );
            }
            Kind::MethodCall(name, _, _) => self.0.push_back(name.clone()),
            _ => {}
        }
    }

    fn leave_statement(&mut self, statement: &Instruction) {
        if let Instruction::Remove(_, Some(hook)) | Instruction::SetField(_, _, _, Some(hook)) =
            statement
        {
            self.0.push_back(hook.clone());
        }
    }
}

fn collect_calls_block(block: &[Instruction], calls: &mut VecDeque<String>) {
    visit_block(block, &mut Calls(calls));
}

#[cfg(test)]
mod tests {
    use super::*;
    use adamantium_ir::typed::ComparisonOperator;

    fn optimize(program: Program, entry: &str, level: Level) -> Program {
        super::optimize(program, entry, level).unwrap()
    }

    fn value(number: i128) -> Expression {
        Expression {
            ty: Type::I32,
            kind: Kind::Constant(types::integer(number, Type::I32).unwrap()),
        }
    }

    fn function(name: &str, instructions: Vec<Instruction>) -> Function {
        Function {
            name: name.into(),
            parameters: 0,
            result: None,
            types: vec![Type::I32],
            instructions,
            parameter_names: Vec::new(),
        }
    }

    fn variable(slot: usize, ty: Type) -> Expression {
        Expression {
            ty,
            kind: Kind::Variable(slot),
        }
    }

    #[test]
    fn folds_scalar_truthiness_and_presence_conditions() {
        let parsed = crate::syntax::parse_modules_with_mode(&[(String::new(),
            "fun main() { if 0 { print.newline(1); } if None { print.newline(2); } if false <- { print.newline(3); } var missing=None:Optional[int]; if missing <- { print.newline(4); } var flag=false:Optional[bool]; if flag { print.newline(5); } }".into())], false).unwrap();
        let input = crate::typed::check(&parsed).unwrap();
        let output = optimize(input, "main", Level::O1);
        let instructions = &output.functions[0].instructions;
        assert!(
            !instructions
                .iter()
                .any(|instruction| matches!(instruction, Instruction::If(..)))
        );
        let printed = instructions
            .iter()
            .filter_map(|instruction| match instruction {
                Instruction::Print(expression, _) => {
                    Some(constant(expression).unwrap().integer(Type::I32))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(printed, [1, 3]);
    }

    #[test]
    fn architecture_extracts_complex_scalar_predicates_without_changing_o0() {
        let parsed = crate::syntax::parse_modules_with_mode(
            &[(
                String::new(),
                "fun main(n:int) { if n>0 && n<10 && n!=5 { print.newline(n); } }".into(),
            )],
            false,
        )
        .unwrap();
        let input = crate::typed::check(&parsed).unwrap();
        let baseline = optimize(input.clone(), "main", Level::O0);
        assert_eq!(baseline.functions.len(), 1);
        let structured = optimize(input, "main", Level::O1);
        assert_eq!(
            structured.functions.len(),
            2,
            "extract a meaningful complex predicate"
        );
        let Instruction::If(condition, _, _) = &structured.functions[0].instructions[0] else {
            panic!("expected branch")
        };
        assert!(matches!(&condition.kind, Kind::Call(_, args) if args.len()==1));
        let predicate = &structured.functions[1];
        assert_eq!(predicate.parameters, 1);
        assert_eq!(predicate.types, vec![Type::I32, Type::Bool]);
    }

    #[test]
    fn o3_unrolls_small_scalar_ranges_and_keeps_final_induction_value() {
        let program = Program {
            functions: vec![function(
                "main",
                vec![
                    Instruction::For(
                        0,
                        value(1),
                        value(4),
                        vec![Instruction::Print(variable(0, Type::I32), true)],
                        adamantium_ir::typed::RangeEnd::Exclusive,
                    ),
                    Instruction::Print(variable(0, Type::I32), true),
                ],
            )],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let o2 = optimize(program.clone(), "main", Level::O2);
        assert!(matches!(
            o2.functions[0].instructions[0],
            Instruction::For(..)
        ));
        let o3 = optimize(program, "main", Level::O3);
        let printed = o3.functions[0]
            .instructions
            .iter()
            .filter_map(|s| match s {
                Instruction::Print(e, _) => constant(e).map(|v| v.integer(Type::I32)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(printed, [1, 2, 3, 4]);
    }

    #[test]
    fn levels_schedule_each_pass_once_and_o0_preserves_expressions() {
        for level in [
            Level::O0,
            Level::O1,
            Level::O2,
            Level::O3,
            Level::Os,
            Level::Oz,
        ] {
            let passes = level.passes();
            for (index, pass) in passes.iter().enumerate() {
                assert!(!passes[..index].contains(pass));
            }
        }
        let program = Program {
            functions: vec![function(
                "main",
                vec![Instruction::Print(
                    Expression {
                        ty: Type::I32,
                        kind: Kind::Binary(
                            ArithmeticOperator::Add,
                            Box::new(value(2)),
                            Box::new(value(3)),
                        ),
                    },
                    true,
                )],
            )],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let unchanged = optimize(program, "main", Level::O0);
        assert!(
            matches!(&unchanged.functions[0].instructions[0], Instruction::Print(e, _) if matches!(e.kind, Kind::Binary(..)))
        );
    }

    #[test]
    fn invalid_ir_is_rejected_even_without_optional_passes() {
        let program = Program {
            functions: vec![function(
                "main",
                vec![Instruction::Print(variable(4, Type::I32), true)],
            )],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let error = super::optimize(program, "main", Level::O0).err().unwrap();
        assert!(error.contains("invalid optimizer input"));
        assert!(error.contains("slot 4"));
    }

    #[test]
    fn value_numbering_invalidates_reassigned_inputs_and_calls() {
        let sum = || Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(variable(2, Type::I32)),
                Box::new(value(5)),
            ),
        };
        let mut f = function(
            "main",
            vec![
                Instruction::Assign(0, sum()),
                Instruction::Assign(2, variable(3, Type::I32)),
                Instruction::Assign(1, sum()),
                Instruction::Call(Expression {
                    ty: Type::None,
                    kind: Kind::Call("mutate".into(), vec![]),
                }),
                Instruction::Assign(1, sum()),
            ],
        );
        f.types = vec![Type::I32; 4];
        dataflow::value_numbering(&mut f);
        for index in [2, 4] {
            assert!(
                matches!(&f.instructions[index], Instruction::Assign(_, e) if matches!(e.kind, Kind::Binary(..)))
            );
        }
    }

    #[test]
    fn dead_store_elimination_preserves_addressed_slots_and_checked_errors() {
        let mut f = function(
            "main",
            vec![
                Instruction::Assign(0, value(1)),
                Instruction::Assign(
                    1,
                    Expression {
                        ty: Type::Offset(Type::I32.id()),
                        kind: Kind::Address(0),
                    },
                ),
                Instruction::Assign(0, value(2)),
                Instruction::Assign(
                    2,
                    Expression {
                        ty: Type::I32,
                        kind: Kind::Binary(
                            ArithmeticOperator::Divide,
                            Box::new(value(1)),
                            Box::new(value(0)),
                        ),
                    },
                ),
            ],
        );
        f.types = vec![Type::I32, Type::Offset(Type::I32.id()), Type::I32];
        dataflow::dead_stores(&mut f);
        assert!(matches!(f.instructions[0], Instruction::Assign(0, _)));
        assert!(matches!(f.instructions[2], Instruction::Assign(0, _)));
        assert!(
            matches!(&f.instructions[3], Instruction::Call(e) if matches!(e.kind, Kind::Binary(ArithmeticOperator::Divide, _, _)))
        );
    }

    #[test]
    fn branch_meet_rejects_different_values_and_loops_invalidate_indirect_calls() {
        let mut block = vec![
            Instruction::If(
                variable(2, Type::Bool),
                vec![Instruction::Assign(0, value(7))],
                vec![Instruction::Assign(0, value(8))],
            ),
            Instruction::Print(variable(0, Type::I32), true),
        ];
        optimize_block(&mut block, &mut HashMap::new());
        assert!(
            matches!(&block[1], Instruction::Print(e, _) if matches!(e.kind, Kind::Variable(0)))
        );
        let mut constants = HashMap::from([(0, (Type::I32, Value { lo: 7, hi: 0 }))]);
        analysis::loop_constants(
            None,
            &[Instruction::Call(Expression {
                ty: Type::None,
                kind: Kind::Call("mutate".into(), vec![]),
            })],
            &mut constants,
        );
        assert!(constants.is_empty());
    }

    #[test]
    fn inlines_scalar_leaf_without_capturing_callee_slots() {
        let mut main = function(
            "main",
            vec![Instruction::Print(
                Expression {
                    ty: Type::I32,
                    kind: Kind::Call("increment".into(), vec![variable(0, Type::I32)]),
                },
                true,
            )],
        );
        main.parameters = 1;
        main.parameter_names = vec!["input".into()];
        let mut leaf = function(
            "increment",
            vec![Instruction::Assign(
                1,
                Expression {
                    ty: Type::I32,
                    kind: Kind::Binary(
                        ArithmeticOperator::Add,
                        Box::new(variable(0, Type::I32)),
                        Box::new(value(1)),
                    ),
                },
            )],
        );
        leaf.parameters = 1;
        leaf.parameter_names = vec!["n".into()];
        leaf.result = Some(1);
        leaf.types = vec![Type::I32; 2];
        let program = Program {
            functions: vec![main, leaf],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert_eq!(program.functions.len(), 1);
        assert!(
            matches!(&program.functions[0].instructions[0], Instruction::Print(e, _) if matches!(e.kind, Kind::Binary(..)))
        );
    }

    #[test]
    fn flattened_terminal_branch_stops_parent_block() {
        let mut block = vec![
            Instruction::If(
                Expression {
                    ty: Type::Bool,
                    kind: Kind::Constant(Value { lo: 1, hi: 0 }),
                },
                vec![Instruction::Return],
                vec![],
            ),
            Instruction::Print(value(99), true),
        ];
        optimize_block(&mut block, &mut HashMap::new());
        assert_eq!(block.len(), 1);
    }

    #[test]
    fn accepts_additional_strict_optimization_levels() {
        assert!(Level::parse("-O3").is_some());
        assert!(Level::parse("-Oz").is_some());
        assert!(Level::parse("-Ofast").is_none());
    }

    #[test]
    fn removes_overwritten_scalar_store() {
        let mut f = function(
            "main",
            vec![
                Instruction::Assign(0, variable(1, Type::I32)),
                Instruction::Assign(0, variable(2, Type::I32)),
                Instruction::Print(variable(0, Type::I32), true),
            ],
        );
        f.types = vec![Type::I32; 3];
        let program = Program {
            functions: vec![f],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert_eq!(program.functions[0].instructions.len(), 2);
    }

    #[test]
    fn reuses_checked_integer_computation_in_straight_line_code() {
        let sum = || Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(variable(2, Type::I32)),
                Box::new(value(5)),
            ),
        };
        let mut f = function(
            "main",
            vec![
                Instruction::Assign(0, sum()),
                Instruction::Assign(1, sum()),
                Instruction::Print(variable(0, Type::I32), true),
                Instruction::Print(variable(1, Type::I32), true),
            ],
        );
        f.types = vec![Type::I32; 3];
        let program = Program {
            functions: vec![f],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert!(
            matches!(&program.functions[0].instructions[1], Instruction::Assign(1, e) if matches!(e.kind, Kind::Variable(0)))
        );
    }

    #[test]
    fn propagates_loop_invariant_constants_but_not_loop_carried_values() {
        let mut block = vec![
            Instruction::Assign(0, value(1)),
            Instruction::Assign(1, value(7)),
            Instruction::While(
                variable(2, Type::Bool),
                vec![
                    Instruction::Print(variable(1, Type::I32), true),
                    Instruction::Assign(
                        0,
                        Expression {
                            ty: Type::I32,
                            kind: Kind::Binary(
                                ArithmeticOperator::Add,
                                Box::new(variable(0, Type::I32)),
                                Box::new(value(1)),
                            ),
                        },
                    ),
                ],
            ),
        ];
        optimize_block(&mut block, &mut HashMap::new());
        let Instruction::While(_, body) = &block[2] else {
            panic!("expected loop")
        };
        assert!(
            matches!(&body[0], Instruction::Print(e, _) if constant(e).is_some_and(|v| v.lo == 7))
        );
        assert!(
            matches!(&body[1], Instruction::Assign(_, e) if matches!(e.kind, Kind::Binary(..)))
        );
    }

    #[test]
    fn identity_keeps_nested_computation() {
        let mut expression = Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(Expression {
                    ty: Type::I32,
                    kind: Kind::Binary(
                        ArithmeticOperator::Multiply,
                        Box::new(variable(0, Type::I32)),
                        Box::new(value(2)),
                    ),
                }),
                Box::new(value(0)),
            ),
        };
        optimize_expression(&mut expression, &mut HashMap::new());
        assert!(matches!(
            expression.kind,
            Kind::Binary(ArithmeticOperator::Multiply, _, _)
        ));
    }

    #[test]
    fn float_identity_preserves_signed_zero_and_subnormal_factors() {
        for (operator, bits) in [
            (ArithmeticOperator::Add, 0),
            (ArithmeticOperator::Multiply, 1),
        ] {
            let mut expression = Expression {
                ty: Type::F64,
                kind: Kind::Binary(
                    operator,
                    Box::new(variable(0, Type::F64)),
                    Box::new(Expression {
                        ty: Type::F64,
                        kind: Kind::Constant(Value { lo: bits, hi: 0 }),
                    }),
                ),
            };
            optimize_expression(&mut expression, &mut HashMap::new());
            assert!(matches!(expression.kind, Kind::Binary(..)));
        }
    }

    #[test]
    fn branch_meet_propagates_only_agreed_constants() {
        let mut block = vec![
            Instruction::If(
                variable(2, Type::Bool),
                vec![Instruction::Assign(0, value(7))],
                vec![Instruction::Assign(0, value(7))],
            ),
            Instruction::Print(variable(0, Type::I32), true),
        ];
        optimize_block(&mut block, &mut HashMap::new());
        assert!(
            matches!(&block[1], Instruction::Print(e, _) if constant(e).is_some_and(|v| v.lo == 7))
        );
    }

    #[test]
    fn inlining_discards_only_instructions_after_the_first_return() {
        let mut program = Program {
            functions: vec![
                function(
                    "main",
                    vec![
                        Instruction::Call(Expression {
                            ty: Type::None,
                            kind: Kind::Call("helper".into(), vec![]),
                        }),
                        Instruction::Print(value(3), true),
                    ],
                ),
                function(
                    "helper",
                    vec![
                        Instruction::Print(value(1), true),
                        Instruction::Return,
                        Instruction::Print(value(2), true),
                    ],
                ),
            ],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        program = optimize(program, "main", Level::O2);
        let prints = program.functions[0]
            .instructions
            .iter()
            .filter_map(|s| {
                if let Instruction::Print(e, _) = s {
                    constant(e).map(|v| v.lo)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(prints, [1, 3]);
    }

    #[test]
    fn calls_invalidate_addressed_constants_but_preserve_unrelated_values() {
        let variable = |slot| Expression {
            ty: Type::I32,
            kind: Kind::Variable(slot),
        };
        let mut block = vec![
            Instruction::Assign(0, value(1)),
            Instruction::Assign(1, value(7)),
            Instruction::Call(Expression {
                ty: Type::None,
                kind: Kind::Call(
                    "mutate".into(),
                    vec![Expression {
                        ty: Type::Offset(Type::I32.id()),
                        kind: Kind::Address(0),
                    }],
                ),
            }),
            Instruction::Print(variable(0), true),
            Instruction::Print(variable(1), true),
        ];
        optimize_block(&mut block, &mut HashMap::new());
        assert!(matches!(
            &block[3],
            Instruction::Print(
                Expression {
                    kind: Kind::Variable(0),
                    ..
                },
                _
            )
        ));
        assert!(matches!(
            &block[4],
            Instruction::Print(
                Expression {
                    kind: Kind::Constant(Value { lo: 7, .. }),
                    ..
                },
                _
            )
        ));
    }

    #[test]
    fn nested_and_indirect_offset_calls_invalidate_before_later_reads() {
        let mut constants = HashMap::from([(0, (Type::I32, Value { lo: 1, hi: 0 }))]);
        let offset = Expression {
            ty: Type::Offset(Type::I32.id()),
            kind: Kind::Variable(2),
        };
        let call = Expression {
            ty: Type::I32,
            kind: Kind::Call("mutate".into(), vec![offset]),
        };
        let mut expression = Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(call),
                Box::new(Expression {
                    ty: Type::I32,
                    kind: Kind::Variable(0),
                }),
            ),
        };
        optimize_expression(&mut expression, &mut constants);
        assert!(
            matches!(expression.kind, Kind::Binary(_, _, ref right) if matches!(right.kind, Kind::Variable(0)))
        );
    }

    #[test]
    fn rejects_inlining_print_expressions_with_callee_local_state() {
        let mut program = Program {
            functions: vec![
                function(
                    "main",
                    vec![Instruction::Call(Expression {
                        ty: Type::None,
                        kind: Kind::Call("helper".into(), vec![]),
                    })],
                ),
                function(
                    "helper",
                    vec![
                        Instruction::Print(
                            Expression {
                                ty: Type::Optional(Type::List(Type::CHAR_ID).id()),
                                kind: Kind::Try(vec![Instruction::Assign(0, value(9))]),
                            },
                            true,
                        ),
                        Instruction::Return,
                        Instruction::Assign(0, value(5)),
                    ],
                ),
            ],
            class_sizes: vec![],
            enum_layouts: Vec::new(),
            classes: vec![],
            package_functions: HashMap::new(),
        };
        inline_small_functions(&mut program, "main", 4);
        assert!(matches!(
            program.functions[0].instructions.as_slice(),
            [Instruction::Call(_)]
        ));
    }

    #[test]
    fn folds_propagates_and_removes_dead_ir() {
        let expression = Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(value(2)),
                Box::new(value(3)),
            ),
        };
        let mut program = Program {
            functions: vec![
                function(
                    "main",
                    vec![
                        Instruction::Assign(0, expression),
                        Instruction::Print(
                            Expression {
                                ty: Type::I32,
                                kind: Kind::Variable(0),
                            },
                            true,
                        ),
                        Instruction::Return,
                        Instruction::Print(value(99), true),
                    ],
                ),
                function("unused", vec![Instruction::Return]),
            ],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };
        program = optimize(program, "main", Level::O2);
        assert_eq!(program.functions.len(), 1);
        assert_eq!(program.functions[0].instructions.len(), 2);
        let Instruction::Print(expression, _) = &program.functions[0].instructions[0] else {
            panic!()
        };
        assert_eq!(constant(expression).unwrap().integer(Type::I32), 5);
    }

    #[test]
    fn retains_transitively_called_functions() {
        let call = Expression {
            ty: Type::None,
            kind: Kind::Call("helper".into(), Vec::new()),
        };
        let program = Program {
            functions: vec![
                function("main", vec![Instruction::Call(call)]),
                function("helper", vec![Instruction::Exit(None)]),
                function("dead", vec![Instruction::Return]),
            ],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert_eq!(
            program
                .functions
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["main", "helper"]
        );
    }

    #[test]
    fn inlines_small_stateless_functions_at_o2() {
        let call = Expression {
            ty: Type::None,
            kind: Kind::Call("announce".into(), Vec::new()),
        };
        let program = Program {
            functions: vec![
                function("main", vec![Instruction::Call(call)]),
                function("announce", vec![Instruction::Print(value(7), true)]),
            ],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert_eq!(program.functions.len(), 1);
        assert!(matches!(
            program.functions[0].instructions.as_slice(),
            [Instruction::Print(
                Expression {
                    kind: Kind::Constant(_),
                    ..
                },
                true
            )]
        ));
    }

    #[test]
    fn os_removes_dead_functions_without_inlining_live_calls() {
        let call = Expression {
            ty: Type::None,
            kind: Kind::Call("announce".into(), Vec::new()),
        };
        let program = Program {
            functions: vec![
                function("main", vec![Instruction::Call(call)]),
                function("announce", vec![Instruction::Print(value(7), true)]),
                function("unused", vec![Instruction::Return]),
            ],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::Os);
        assert_eq!(
            program
                .functions
                .iter()
                .map(|function| function.name.as_str())
                .collect::<Vec<_>>(),
            ["main", "announce"]
        );
        assert!(matches!(
            program.functions[0].instructions.as_slice(),
            [Instruction::Call(Expression {
                kind: Kind::Call(name, arguments),
                ..
            })] if name == "announce" && arguments.is_empty()
        ));
    }

    #[test]
    fn preserves_unused_expressions_that_can_raise_runtime_errors() {
        let maximum = Expression {
            ty: Type::I8,
            kind: Kind::Constant(types::integer(127, Type::I8).unwrap()),
        };
        let one = Expression {
            ty: Type::I8,
            kind: Kind::Constant(types::integer(1, Type::I8).unwrap()),
        };
        let overflowing = Expression {
            ty: Type::I8,
            kind: Kind::Binary(ArithmeticOperator::Add, Box::new(maximum), Box::new(one)),
        };
        let mut function = function("main", vec![Instruction::Assign(0, overflowing)]);
        function.types[0] = Type::I8;
        let program = Program {
            functions: vec![function],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };
        let program = optimize(program, "main", Level::O2);
        assert!(matches!(
            program.functions[0].instructions[0],
            Instruction::Call(Expression {
                kind: Kind::Binary(..),
                ..
            })
        ));
    }

    #[test]
    fn keeps_wide_optional_allocation_in_the_generated_program() {
        let source = Expression {
            ty: Type::F128,
            kind: Kind::Constant(types::literal("1.25", Type::F128).unwrap()),
        };
        let mut expression = Expression {
            ty: Type::Optional(Type::F128.id()),
            kind: Kind::Convert(Box::new(source)),
        };
        optimize_expression(&mut expression, &mut HashMap::new());
        assert!(matches!(expression.kind, Kind::Convert(_)));
    }

    #[test]
    fn does_not_propagate_pre_loop_constants_into_repeated_iterations() {
        let variable = || Expression {
            ty: Type::I32,
            kind: Kind::Variable(0),
        };
        let increment = Expression {
            ty: Type::I32,
            kind: Kind::Binary(
                ArithmeticOperator::Add,
                Box::new(variable()),
                Box::new(value(1)),
            ),
        };
        let stop = Expression {
            ty: Type::Bool,
            kind: Kind::Compare(
                ComparisonOperator::Equal,
                Box::new(variable()),
                Box::new(value(2)),
            ),
        };
        let program = Program {
            functions: vec![function(
                "main",
                vec![
                    Instruction::Assign(0, value(0)),
                    Instruction::Loop(vec![
                        Instruction::Assign(0, increment),
                        Instruction::If(stop, vec![Instruction::Break], Vec::new()),
                    ]),
                ],
            )],
            class_sizes: Vec::new(),
            enum_layouts: Vec::new(),
            classes: Vec::new(),
            package_functions: HashMap::new(),
        };

        let program = optimize(program, "main", Level::O1);
        let Instruction::Loop(body) = &program.functions[0].instructions[1] else {
            panic!("loop expected");
        };
        assert!(matches!(
            body.as_slice(),
            [
                Instruction::Assign(
                    0,
                    Expression {
                        kind: Kind::Binary(_, _, _),
                        ..
                    }
                ),
                Instruction::If(
                    Expression {
                        kind: Kind::Compare(_, _, _),
                        ..
                    },
                    _,
                    _
                )
            ]
        ));
    }
}
