//! Checked evaluation of scalar expressions using the runtime arithmetic rules.
use super::{Expression, Kind, Type, Value, types};
use adamantium_ir::typed::{ArithmeticOperator, ComparisonOperator, LogicalOperator};

pub fn arithmetic_code(operator: ArithmeticOperator) -> u32 {
    match operator {
        ArithmeticOperator::Add => 0,
        ArithmeticOperator::Subtract => 1,
        ArithmeticOperator::Multiply => 2,
        ArithmeticOperator::Divide => 3,
        ArithmeticOperator::Remainder => 13,
        ArithmeticOperator::Power => 23,
    }
}
pub fn comparison_code(operator: ComparisonOperator) -> u32 {
    match operator {
        ComparisonOperator::Equal => 7,
        ComparisonOperator::NotEqual => 8,
        ComparisonOperator::Less => 9,
        ComparisonOperator::LessEqual => 10,
        ComparisonOperator::Greater => 11,
        ComparisonOperator::GreaterEqual => 12,
    }
}

pub(super) fn evaluate(expr: &Expression, remaining: &mut usize) -> Result<Value, String> {
    *remaining = remaining
        .checked_sub(1)
        .ok_or("comptime expression exceeded its evaluation budget")?;
    let zero = Value::default();
    let boolean = |value: bool| Value {
        lo: u64::from(value),
        hi: 0,
    };
    if !expr.ty.numeric()
        && !matches!(
            expr.ty,
            Type::Bool | Type::Char | Type::Enum(_) | Type::None
        )
    {
        return Err(format!(
            "comptime does not support values of type {}",
            expr.ty
        ));
    }
    match &expr.kind {
        Kind::Constant(value) => Ok(*value),
        Kind::Negate(value) => {
            types::operation(4, expr.ty, evaluate(value, remaining)?, zero, zero)
        }
        Kind::Not(value) => Ok(boolean(evaluate(value, remaining)?.lo == 0)),
        Kind::Logical(op, a, b) => {
            let left = evaluate(a, remaining)?.lo != 0;
            let value = match op {
                LogicalOperator::And => left && evaluate(b, remaining)?.lo != 0,
                LogicalOperator::Or => left || evaluate(b, remaining)?.lo != 0,
            };
            Ok(boolean(value))
        }
        Kind::Binary(op, a, b) => types::operation(
            arithmetic_code(*op),
            expr.ty,
            evaluate(a, remaining)?,
            evaluate(b, remaining)?,
            zero,
        ),
        Kind::Compare(op, a, b) => types::operation(
            comparison_code(*op),
            a.ty,
            evaluate(a, remaining)?,
            evaluate(b, remaining)?,
            zero,
        ),
        Kind::Convert(value) => types::convert(evaluate(value, remaining)?, value.ty, expr.ty),
        _ => Err("comptime expression requires a runtime value or operation".into()),
    }
}
