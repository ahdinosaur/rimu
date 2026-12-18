//! An index, a slice and `length` of a string count characters, so a string
//! agrees with the list of its characters. "é" is two bytes and "𝄞" four.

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
    let error = eval(r#""é𝄞x"[3]"#).expect_err("three characters");
    let EvalError::IndexOutOfBounds { index, length, .. } = error else {
        panic!("expected IndexOutOfBounds, got {error:?}");
    };
    assert_eq!((index, length), (3, 3));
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
