//! The operators of the language on values (IR-80 to IR-83). A pair of types
//! without a row in the table is a `type_error`.

use std::cmp::Ordering;

use crate::{Fault, Value};

fn undefined(values: &[&Value]) -> Fault {
    if values.iter().any(|v| matches!(v, Value::Inferred(_))) {
        Fault::NotAccepted
    } else {
        Fault::TypeError
    }
}

/// `left + right`.
///
/// # Errors
///
/// `overflow`, `currency_mismatch`, `type_error` or `not_accepted`.
pub fn add(left: &Value, right: &Value) -> Result<Value, Fault> {
    Ok(match (left, right) {
        (Value::Int(a), Value::Int(b)) => Value::Int(a.plus(*b)?),
        (Value::Int(a), Value::Dec(b)) | (Value::Dec(b), Value::Int(a)) => {
            Value::Dec(b.plus((*a).into())?)
        }
        (Value::Dec(a), Value::Dec(b)) => Value::Dec(a.plus(*b)?),
        (Value::Money(a), Value::Money(b)) => Value::Money(a.plus(*b)?),
        (Value::List(a), Value::List(b)) => Value::List(a.iter().chain(b).cloned().collect()),
        _ => return Err(undefined(&[left, right])),
    })
}

/// `left - right`.
///
/// # Errors
///
/// `overflow`, `currency_mismatch`, `type_error` or `not_accepted`.
pub fn sub(left: &Value, right: &Value) -> Result<Value, Fault> {
    if matches!((left, right), (Value::List(_), _) | (_, Value::List(_))) {
        return Err(Fault::TypeError);
    }
    add(left, &negate(right)?)
}

/// `left * right`.
///
/// # Errors
///
/// `overflow`, `type_error` or `not_accepted`.
pub fn mul(left: &Value, right: &Value) -> Result<Value, Fault> {
    Ok(match (left, right) {
        (Value::Int(a), Value::Int(b)) => Value::Int(a.times(*b)?),
        (Value::Int(a), Value::Dec(b)) | (Value::Dec(b), Value::Int(a)) => {
            Value::Dec(b.times((*a).into())?)
        }
        (Value::Dec(a), Value::Dec(b)) => Value::Dec(a.times(*b)?),
        (Value::Money(m), Value::Int(n)) | (Value::Int(n), Value::Money(m)) => {
            Value::Money(m.times(*n)?)
        }
        _ => return Err(undefined(&[left, right])),
    })
}

/// `-value`.
///
/// # Errors
///
/// `type_error` or `not_accepted`.
pub fn negate(value: &Value) -> Result<Value, Fault> {
    Ok(match value {
        Value::Int(n) => Value::Int(n.negated()),
        Value::Dec(n) => Value::Dec(n.negated()),
        Value::Money(m) => Value::Money(m.negated()),
        _ => return Err(undefined(&[value])),
    })
}

/// The absolute value.
///
/// # Errors
///
/// `type_error` or `not_accepted`.
pub fn abs(value: &Value) -> Result<Value, Fault> {
    Ok(match value {
        Value::Int(n) => Value::Int(n.abs()),
        Value::Dec(n) => Value::Dec(n.abs()),
        Value::Money(m) => Value::Money(m.abs()),
        _ => return Err(undefined(&[value])),
    })
}

/// `left == right`: the canonical texts are equal without the origins of
/// rows, and an `Int` is a `Dec`.
///
/// # Errors
///
/// `type_error` for values of two types or an `Option`, `not_accepted`.
pub fn equal(left: &Value, right: &Value) -> Result<bool, Fault> {
    let (a, b) = (left.plain()?, right.plain()?);
    let comparable = match (&a, &b) {
        (Value::Option(_), _) | (_, Value::Option(_)) => false,
        (Value::Enum(a), Value::Enum(b)) => a.ty() == b.ty(),
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    if !comparable {
        return Err(Fault::TypeError);
    }
    Ok(a == b)
}

/// The order of two values that `<` takes.
///
/// # Errors
///
/// `currency_mismatch`, `type_error` or `not_accepted`.
pub fn compare(left: &Value, right: &Value) -> Result<Ordering, Fault> {
    Ok(match (left, right) {
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Int(a), Value::Dec(b)) => crate::Dec::from(*a).cmp(b),
        (Value::Dec(a), Value::Int(b)) => a.cmp(&(*b).into()),
        (Value::Dec(a), Value::Dec(b)) => a.cmp(b),
        (Value::Date(a), Value::Date(b)) => a.cmp(b),
        (Value::Month(a), Value::Month(b)) => a.cmp(b),
        (Value::Money(a), Value::Money(b)) => {
            let (a, b) = a.amounts(*b)?;
            a.cmp(&b)
        }
        _ => return Err(undefined(&[left, right])),
    })
}

/// `value in list`. Every item is compared, and a value that has no `==` is
/// refused for an empty list too.
///
/// # Errors
///
/// `type_error` or `not_accepted`.
pub fn is_in(value: &Value, list: &[Value]) -> Result<bool, Fault> {
    equal(value, value)?;
    list.iter()
        .try_fold(false, |found, item| Ok(equal(value, item)? || found))
}
