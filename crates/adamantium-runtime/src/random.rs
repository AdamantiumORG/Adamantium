use crate::{
    Request,
    types::{self, Type, Value},
};
use adamantium_stdlib::random::next_u64;

fn below(width: u128) -> u128 {
    // Rejection sampling avoids modulo bias, including the full u64 range.
    let limit = (1u128 << 64) / width * width;
    loop {
        let n = u128::from(next_u64());
        if n < limit {
            return n % width;
        }
    }
}
fn unit() -> f64 {
    (next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
}
fn float(n: f64) -> Value {
    Value {
        lo: n.to_bits(),
        hi: 0,
    }
}

pub unsafe fn evaluate(r: &Request, ty: Type) -> Result<Value, String> {
    match r.operation {
        1100 => Ok(float(unit())),
        1101 if ty == Type::F64 => {
            let a = f64::from_bits(r.a.lo);
            let b = f64::from_bits(r.b.lo);
            if !a.is_finite() || !b.is_finite() || a > b {
                return Err("rng: invalid finite range".into());
            }
            let t = unit();
            Ok(float(((1.0 - t) * a + t * b).clamp(a, b)))
        }
        1101 => {
            let a = r.a.integer(ty);
            let b = r.b.integer(ty);
            if a > b {
                return Err("rng: lower bound exceeds upper bound".into());
            }
            types::integer(a + below((b - a + 1) as u128) as i128, ty)
        }
        1102 => Ok(Value {
            lo: below(2) as u64,
            hi: 0,
        }),
        1103 | 1104 => {
            let n = r.a.hi as usize;
            if n == 0 {
                return if r.operation == 1103 {
                    Err("choise: empty list".into())
                } else {
                    Ok(r.a)
                };
            }
            if ty == Type::Char && r.operation == 1103 {
                return types::operation(
                    15,
                    Type::List(Type::CHAR_ID),
                    r.a,
                    Value {
                        lo: below(n as u128) as u64,
                        hi: 0,
                    },
                    Value::default(),
                );
            }
            if ty == Type::List(Type::CHAR_ID) && r.operation == 1104 {
                let mut values =
                    types::with_characters(r.a, |text| text.chars().collect::<Vec<_>>())?;
                for i in (1..n).rev() {
                    values.swap(i, below((i + 1) as u128) as usize);
                }
                return Ok(types::character_list(values.into_iter().collect()));
            }
            let values = unsafe { std::slice::from_raw_parts(r.a.lo as *const Value, n) };
            if r.operation == 1103 {
                return Ok(values[below(n as u128) as usize]);
            }
            let mut values = values.to_vec();
            for i in (1..n).rev() {
                values.swap(i, below((i + 1) as u128) as usize);
            }
            Ok(Value {
                lo: types::managed_object(values.into_boxed_slice()) as u64,
                hi: n as u64,
            })
        }
        1105 => {
            let a = r.a.integer(Type::I64);
            let b = r.b.integer(Type::I64);
            if b <= 0 || a < 0 || a > b {
                return Err("pick: expected 0 <= chances <= total and total > 0".into());
            }
            Ok(Value {
                lo: u64::from(below(b as u128) < a as u128),
                hi: 0,
            })
        }
        _ => Err("invalid random operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(op: u32, ty: Type, a: Value, b: Value) -> Result<Value, String> {
        unsafe {
            evaluate(
                &Request {
                    operation: op,
                    ty: ty.id(),
                    from: ty.id(),
                    a,
                    b,
                    c: Value::default(),
                    output: Value::default(),
                    reserved: 0,
                },
                ty,
            )
        }
    }
    #[test]
    fn integer_ranges_include_singletons_and_support_full_width() {
        for ty in [Type::I64, Type::U64] {
            let (low, high) = ty.bounds();
            let a = types::integer(low, ty).unwrap();
            let b = types::integer(high, ty).unwrap();
            assert_eq!(run(1101, ty, a, a).unwrap(), a);
            assert_eq!(run(1101, ty, b, b).unwrap(), b);
            for _ in 0..100 {
                run(1101, ty, a, b).unwrap();
            }
            assert!(run(1101, ty, b, a).is_err());
        }
    }
    #[test]
    fn probability_and_empty_list_boundaries() {
        let value = |n| types::integer(n, Type::I64).unwrap();
        assert_eq!(run(1105, Type::Bool, value(0), value(100)).unwrap().lo, 0);
        assert_eq!(run(1105, Type::Bool, value(100), value(100)).unwrap().lo, 1);
        for (a, b) in [(-1, 100), (101, 100), (0, 0)] {
            assert!(run(1105, Type::Bool, value(a), value(b)).is_err());
        }
        assert!(run(1103, Type::I32, Value::default(), Value::default()).is_err());
        assert_eq!(
            run(
                1104,
                Type::List(Type::I32.id()),
                Value::default(),
                Value::default()
            )
            .unwrap(),
            Value::default()
        );
    }
}
