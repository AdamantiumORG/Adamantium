use super::*;
use std::{hint::black_box, time::Instant};

fn local(slot: usize) -> Expression {
    Expression {
        ty: Type::I32,
        kind: Kind::Variable(slot),
    }
}

fn literal(value: i128) -> Expression {
    Expression {
        ty: Type::I32,
        kind: Kind::Constant(types::integer(value, Type::I32).unwrap()),
    }
}

fn sum(a: Expression, b: Expression) -> Expression {
    Expression {
        ty: Type::I32,
        kind: Kind::Binary(ArithmeticOperator::Add, Box::new(a), Box::new(b)),
    }
}

fn function(instructions: Vec<Instruction>, slots: usize) -> Function {
    Function {
        name: "main".into(),
        parameters: 0,
        result: None,
        types: vec![Type::I32; slots],
        instructions,
        parameter_names: vec![],
    }
}

// An execution oracle, independent of the optimizer's keys and invalidation.
fn execute(function: &Function) -> Result<Vec<Value>, String> {
    fn evaluate(expression: &Expression, locals: &[Value]) -> Result<Value, String> {
        match &expression.kind {
            Kind::Constant(value) => Ok(*value),
            Kind::Variable(slot) => Ok(locals[*slot]),
            Kind::Binary(op, a, b) => types::operation(
                arithmetic_code(*op),
                expression.ty,
                evaluate(a, locals)?,
                evaluate(b, locals)?,
                Value::default(),
            ),
            _ => panic!("unsupported oracle expression"),
        }
    }
    let mut locals = vec![Value::default(); function.types.len()];
    let mut printed = vec![];
    for statement in &function.instructions {
        match statement {
            Instruction::Assign(slot, expression) => locals[*slot] = evaluate(expression, &locals)?,
            Instruction::Print(expression, _) => printed.push(evaluate(expression, &locals)?),
            Instruction::Move(destination, source) => {
                locals[*destination] = std::mem::take(&mut locals[*source]);
            }
            Instruction::Release(slot) => locals[*slot] = Value::default(),
            _ => panic!("unsupported oracle statement"),
        }
    }
    Ok(printed)
}

#[test]
fn generated_assignments_preserve_values_and_checked_errors() {
    // Reusing a stale operand or overwritten result must change this oracle.
    for seed in 1_u64..=256 {
        let mut state = seed;
        let mut instructions = (0..8)
            .map(|slot| Instruction::Assign(slot, literal(slot as i128 - 4)))
            .collect::<Vec<_>>();
        for _ in 0..96 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let slot = (state >> 32) as usize % 8;
            let a = (state >> 40) as usize % 8;
            let b = (state >> 48) as usize % 8;
            let expression = match state % 4 {
                0 => literal((state % 17) as i128 - 8),
                1 => local(a),
                _ => sum(local(a), local(b)),
            };
            instructions.push(Instruction::Assign(slot, expression));
        }
        instructions.extend((0..8).map(|slot| Instruction::Print(local(slot), true)));
        let mut input = function(instructions, 8);
        let expected = execute(&input);
        value_numbering(&mut input);
        assert_eq!(execute(&input), expected, "seed {seed}");
    }
}

#[test]
fn overwritten_cached_result_is_not_reused() {
    let mut input = function(
        vec![
            Instruction::Assign(0, literal(7)),
            Instruction::Assign(1, sum(local(0), literal(5))),
            Instruction::Assign(1, literal(99)),
            Instruction::Assign(2, sum(local(0), literal(5))),
            Instruction::Print(local(2), true),
        ],
        3,
    );
    value_numbering(&mut input);
    assert_eq!(
        execute(&input).unwrap(),
        vec![types::integer(12, Type::I32).unwrap()]
    );
}

#[test]
fn operand_writes_do_not_hide_a_later_checked_overflow() {
    let mut input = function(
        vec![
            Instruction::Assign(0, literal(i32::MAX as i128 - 1)),
            Instruction::Assign(1, sum(local(0), literal(1))),
            Instruction::Assign(0, literal(i32::MAX as i128)),
            Instruction::Assign(2, sum(local(0), literal(1))),
            Instruction::Print(local(2), true),
        ],
        3,
    );
    value_numbering(&mut input);
    assert_eq!(
        execute(&input),
        Err("value 2147483648 is outside the range of i32".into())
    );
}

#[test]
fn self_writes_preserve_results_and_unrelated_reuse() {
    let mut input = function(
        vec![
            Instruction::Assign(0, literal(4)),
            Instruction::Assign(1, sum(local(0), literal(5))),
            Instruction::Assign(2, literal(1)),
            Instruction::Assign(2, sum(local(2), literal(1))),
            Instruction::Assign(3, sum(local(0), literal(5))),
            Instruction::Print(local(2), true),
            Instruction::Print(local(3), true),
        ],
        4,
    );
    value_numbering(&mut input);
    assert_eq!(
        execute(&input).unwrap(),
        vec![
            types::integer(2, Type::I32).unwrap(),
            types::integer(9, Type::I32).unwrap()
        ]
    );
    assert!(
        matches!(&input.instructions[4], Instruction::Assign(3, e) if matches!(e.kind, Kind::Variable(1)))
    );
}

#[test]
#[ignore = "release-mode scaling benchmark; run alone on an idle machine"]
fn value_numbering_scaling() {
    fn measure(count: usize) -> f64 {
        let input = function(
            (1..=count)
                .map(|slot| Instruction::Assign(slot, sum(local(0), literal(slot as i128))))
                .collect(),
            count + 1,
        );
        let mut warm = input.clone();
        value_numbering(black_box(&mut warm));
        let mut samples = (0..7)
            .map(|_| {
                let mut work = input.clone();
                let started = Instant::now();
                value_numbering(black_box(&mut work));
                let elapsed = started.elapsed().as_secs_f64();
                black_box(work);
                elapsed
            })
            .collect::<Vec<_>>();
        samples.sort_by(f64::total_cmp);
        println!(
            "assignments={count}, median_us={:.3}, min_us={:.3}, max_us={:.3}",
            samples[3] * 1e6,
            samples[0] * 1e6,
            samples[6] * 1e6
        );
        samples[3]
    }
    let small = measure(1_000);
    let large = measure(10_000);
    let growth = large / small;
    println!("10x_input_growth={growth:.3}");
    assert!(
        growth < 35.0,
        "value numbering should avoid quadratic scaling; 10x input took {growth:.2}x as long"
    );
}

#[test]
fn transfer_and_release_invalidate_cleared_storage_during_constant_propagation() {
    let mut function = function(
        vec![
            Instruction::Assign(0, literal(7)),
            Instruction::Assign(1, literal(9)),
            Instruction::Move(1, 0),
            Instruction::Print(local(0), true),
            Instruction::Print(local(1), true),
            Instruction::Release(1),
            Instruction::Print(local(1), true),
        ],
        2,
    );
    let expected = execute(&function).unwrap();
    optimize_block(&mut function.instructions, &mut HashMap::new());
    assert_eq!(execute(&function).unwrap(), expected);
}
