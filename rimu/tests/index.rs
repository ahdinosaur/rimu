//! An index and a slice of a list and of a string, and `length` of a string.
//!
//! A string counts characters, so it agrees with the list of its characters.
//! "é" is two bytes and "𝄞" four.

use std::{cell::RefCell, rc::Rc};

use pretty_assertions::assert_eq;
use rimu::{create_stdlib, evaluate, parse, Environment, EvalError, SourceId, Value};

fn eval(code: &str) -> Result<Value, EvalError> {
    let (block, errors) = parse(code, SourceId::empty());
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    let block = block.expect("block parsed");

    let mut env = Environment::new();
    for (key, value) in create_stdlib() {
        env.insert(key, value);
    }

    evaluate(&block, Rc::new(RefCell::new(env))).map(|value| value.into_inner())
}

fn string(value: &str) -> Value {
    Value::String(value.into())
}

/// The numbers of a list, without the spans its items carry from the source.
fn numbers(value: Value) -> Vec<i64> {
    let Value::List(items) = value else {
        panic!("expected a list, got {value:?}");
    };
    items
        .into_iter()
        .map(|item| match item.into_inner() {
            Value::Number(number) => number.to_string().parse().expect("an integer"),
            item => panic!("expected a number, got {item:?}"),
        })
        .collect()
}

/// The index and the length that an index out of bounds is refused with.
fn out_of_bounds(code: &str) -> (isize, usize) {
    let error = eval(code).expect_err(code);
    let EvalError::IndexOutOfBounds { index, length, .. } = error else {
        panic!("{code}: expected IndexOutOfBounds, got {error:?}");
    };
    (index, length)
}

#[test]
fn an_index_into_a_string_counts_characters() {
    let cases = [
        (r#""é𝄞x"[0]"#, "é"),
        (r#""é𝄞x"[1]"#, "𝄞"),
        (r#""é𝄞x"[2]"#, "x"),
        (r#""é𝄞x"[-1]"#, "x"),
        (r#""é𝄞x"[-2]"#, "𝄞"),
    ];
    for (code, expected) in cases {
        assert_eq!(eval(code).expect(code), string(expected), "{code}");
    }
}

#[test]
fn an_index_past_the_last_character_is_out_of_bounds() {
    assert_eq!(out_of_bounds(r#""é𝄞x"[3]"#), (3, 3));
}

#[test]
fn a_slice_of_a_string_counts_characters() {
    let cases = [
        (r#""é𝄞x"[1:]"#, "𝄞x"),
        (r#""é𝄞x"[-2:]"#, "𝄞x"),
        (r#""é𝄞x"[:1]"#, "é"),
        (r#""é𝄞x"[:2]"#, "é𝄞"),
        (r#""é𝄞x"[:3]"#, "é𝄞x"),
        (r#""é𝄞x"[1:2]"#, "𝄞"),
        (r#""é𝄞x"[0:3]"#, "é𝄞x"),
    ];
    for (code, expected) in cases {
        assert_eq!(eval(code).expect(code), string(expected), "{code}");
    }
}

#[test]
fn length_of_a_string_counts_characters() {
    assert_eq!(
        eval(r#"length("é𝄞x")"#).expect("length"),
        Value::Number(3.into())
    );
}

#[test]
fn an_index_of_minus_the_length_is_the_first_item() {
    assert_eq!(
        eval("[1, 2, 3][-3]").expect("list"),
        Value::Number(1.into())
    );
    assert_eq!(eval(r#""é𝄞x"[-3]"#).expect("string"), string("é"));
}

#[test]
fn a_slice_from_minus_the_length_is_the_whole() {
    assert_eq!(numbers(eval("[1, 2, 3][-3:]").expect("list")), [1, 2, 3]);
    assert_eq!(eval(r#""é𝄞x"[-3:]"#).expect("string"), string("é𝄞x"));
}

#[test]
fn a_slice_to_minus_the_length_is_empty() {
    assert_eq!(numbers(eval("[1, 2, 3][:-3]").expect("list")), []);
    assert_eq!(eval(r#""é𝄞x"[:-3]"#).expect("string"), string(""));
    assert_eq!(numbers(eval("[][:0]").expect("empty list")), []);
}

#[test]
fn an_index_of_one_less_than_minus_the_length_is_out_of_bounds() {
    let cases = [
        ("[1, 2, 3][-4]", (-4, 3)),
        ("[1, 2, 3][-4:]", (-4, 3)),
        ("[1, 2, 3][:-4]", (-4, 3)),
        (r#""é𝄞x"[-4]"#, (-4, 3)),
        (r#""é𝄞x"[-4:]"#, (-4, 3)),
        (r#""é𝄞x"[:-4]"#, (-4, 3)),
        ("[][-1]", (-1, 0)),
    ];
    for (code, expected) in cases {
        assert_eq!(out_of_bounds(code), expected, "{code}");
    }
}

#[test]
fn an_empty_list_or_string_has_no_first_item() {
    assert_eq!(out_of_bounds("[][0]"), (0, 0));
    assert_eq!(out_of_bounds(r#"""[0]"#), (0, 0));
}
