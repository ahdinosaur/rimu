use std::{cell::RefCell, path::PathBuf, rc::Rc, slice::from_ref};

use rimu_eval::call;
use rimu_meta::{Span, Spanned};
use rimu_value::{
    Environment, EvalError, Function, FunctionBody, NativeFunction, Number, SerdeValue,
    SerdeValueObject, SpannedValue, Value,
};
use typed_path::Utf8TypedPathBuf;

pub fn create_stdlib() -> SerdeValueObject {
    let mut lib = SerdeValueObject::new();
    lib.insert("length".into(), length().into());
    lib.insert("map".into(), map().into());
    lib.insert("range".into(), range().into());
    lib.insert("host_path".into(), host_path().into());
    lib.insert("target_path".into(), target_path().into());
    lib.insert("to_string".into(), to_string().into());
    lib
}

fn empty_env() -> Rc<RefCell<Environment>> {
    Rc::new(RefCell::new(Environment::new()))
}

pub fn length() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        let value = match arg {
            Value::List(list) => list.len().into(),
            // A string's length counts characters, the unit its index counts.
            Value::String(string) => string.chars().count().into(),
            _ => {
                return Err(EvalError::TypeError {
                    span: arg_span.clone(),
                    expected: "list | string".into(),
                    got: Box::new(arg.clone().into()),
                })
            }
        };
        Ok(Spanned::new(value, span))
    };
    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("length", function)),
    }
}
pub fn map() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        match arg {
            Value::Object(object) => {
                let list_arg = object.get("list").map(|a| a.inner());
                let mapper_arg = object.get("each").map(|a| a.inner());
                match (list_arg, mapper_arg) {
                    (Some(Value::List(list)), Some(Value::Function(mapper))) => map_op(
                        span,
                        MapOptions {
                            list: list.clone(),
                            mapper: mapper.clone(),
                        },
                    ),
                    _ => Err(EvalError::TypeError {
                        span: arg_span.clone(),
                        expected: "{ list: list, each: (item) => next }".into(),
                        got: Box::new(arg.clone().into()),
                    }),
                }
            }
            _ => Err(EvalError::TypeError {
                span: arg_span.clone(),
                expected: "object".into(),
                got: Box::new(arg.clone().into()),
            }),
        }
    };

    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("map", function)),
    }
}

struct MapOptions {
    list: Vec<SpannedValue>,
    mapper: Function,
}

fn map_op(span: Span, options: MapOptions) -> Result<SpannedValue, EvalError> {
    let MapOptions { list, mapper } = options;
    let next_list = list
        .iter()
        .map(|item| call(span.clone(), mapper.clone(), from_ref(item)))
        .collect::<Result<Vec<SpannedValue>, EvalError>>()?;
    Ok(Spanned::new(Value::List(next_list), span))
}

pub fn range() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        match arg {
            Value::Object(object) => {
                let start = object.get("start");
                let end = object.get("end");
                let start = start.map(|a| a.clone().take());
                let end = end.map(|a| a.clone().take());
                match (start, end) {
                    (None, None) => Ok(Spanned::new(Value::List(vec![]), span)),
                    (None, Some((Value::Number(end), end_span))) => {
                        let end = end.to_usize().ok_or_else(|| EvalError::TypeError {
                            span: end_span,
                            expected: "zero or positive integer".into(),
                            got: Box::new(SerdeValue::Number(end)),
                        })?;
                        range_op(span, RangeOptions { start: None, end })
                    }
                    (
                        Some((Value::Number(start), start_span)),
                        Some((Value::Number(end), end_span)),
                    ) => {
                        let start = start.to_usize().ok_or_else(|| EvalError::TypeError {
                            span: start_span,
                            expected: "zero or positive integer".into(),
                            got: Box::new(SerdeValue::Number(start)),
                        })?;
                        let end = end.to_usize().ok_or_else(|| EvalError::TypeError {
                            span: end_span,
                            expected: "zero or positive integer".into(),
                            got: Box::new(SerdeValue::Number(end)),
                        })?;
                        range_op(
                            span,
                            RangeOptions {
                                start: Some(start),
                                end,
                            },
                        )
                    }
                    _ => Err(EvalError::TypeError {
                        span: arg_span.clone(),
                        expected: "{ start?: number, end: number }".into(),
                        got: Box::new(arg.clone().into()),
                    }),
                }
            }
            _ => Err(EvalError::TypeError {
                span: arg_span.clone(),
                expected: "object".into(),
                got: Box::new(arg.clone().into()),
            }),
        }
    };

    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("range", function)),
    }
}

struct RangeOptions {
    start: Option<usize>,
    end: usize,
}

fn range_op(span: Span, options: RangeOptions) -> Result<SpannedValue, EvalError> {
    let RangeOptions { start, end } = options;
    let start = start.unwrap_or(0);
    let list = (start..end)
        .map(|i| Spanned::new(Value::Number(Number::from(i)), span.clone()))
        .collect();
    Ok(Spanned::new(Value::List(list), span))
}

/// Construct a [`Value::HostPath`] from a relative string, resolved against
/// the directory of the source file the call appears in. The resolved path is
/// absolute when the source id is itself an absolute path, so it can be
/// forwarded across sub-plan boundaries without losing its anchor.
///
/// Errors when the source id has no parent directory (e.g. an empty source
/// id). Sources without a directory component (e.g. `"test.rimu"`) resolve
/// against the current working directory.
pub fn host_path() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        let Value::String(rel) = arg else {
            return Err(EvalError::TypeError {
                span: arg_span.clone(),
                expected: "string".into(),
                got: Box::new(arg.clone().into()),
            });
        };
        let source_path = PathBuf::from(span.source().as_str());
        // Note(cc): "no parent" is reported via TypeError because no other
        // EvalError variant fits today. The user-facing message is meaningful
        // even if the variant is a stretch — consider a dedicated variant
        // (e.g. `MissingSourceContext`) if more stdlib functions need it.
        let Some(source_dir) = source_path.parent() else {
            return Err(EvalError::TypeError {
                span: span.clone(),
                expected: "source id with a parent directory (host_path needs a directory to resolve against)".into(),
                got: Box::new(SerdeValue::String(span.source().as_str().to_string())),
            });
        };
        let path = source_dir.join(rel);
        Ok(Spanned::new(Value::HostPath(path), span))
    };
    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("host_path", function)),
    }
}

/// Construct a [`Value::TargetPath`] from an absolute path string, Unix or
/// Windows. The stdlib knows nothing of the machine the path is for, so the
/// text says which it is: a Unix path starts with `/`, and a Windows path
/// starts with a drive's root, a letter, `:` and `\`, as `C:\`. The path is
/// held as written, and nothing more of its spelling is checked here.
///
/// Errors if the input is neither form. The type's contract is "absolute path
/// on a remote machine", and a relative path here is almost always a bug at
/// the call site. So a Windows path with no drive's root is refused: one from
/// a drive's current directory as `C:x`, one that writes the root as `C:/`, a
/// UNC path and a device path.
pub fn target_path() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        let Value::String(s) = arg else {
            return Err(EvalError::TypeError {
                span: arg_span.clone(),
                expected: "string".into(),
                got: Box::new(arg.clone().into()),
            });
        };
        let starts_at_a_drive_s_root = matches!(
            s.as_bytes(),
            [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()
        );
        let path = if s.starts_with('/') {
            Utf8TypedPathBuf::from_unix(s)
        } else if starts_at_a_drive_s_root {
            Utf8TypedPathBuf::from_windows(s)
        } else {
            return Err(EvalError::TypeError {
                span: arg_span.clone(),
                expected: r"absolute path: a Unix path, which starts with '/', or a Windows path, which starts with a drive's root such as 'C:\'".into(),
                got: Box::new(arg.clone().into()),
            });
        };
        Ok(Spanned::new(Value::TargetPath(path), span))
    };
    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("target_path", function)),
    }
}

/// Render a value as a [`Value::String`]. The escape hatch for paths: a plan
/// that wants to embed a path inside a string (e.g. a podman volume entry
/// `<host>:/<container>`) can call `to_string` to drop the path type and
/// continue with plain string concatenation.
pub fn to_string() -> Function {
    let function = |span: Span, args: &[Spanned<Value>]| -> Result<SpannedValue, EvalError> {
        let (arg, arg_span) = &args[0].clone().take();
        let s = match arg {
            Value::String(s) => s.clone(),
            Value::HostPath(p) => p.display().to_string(),
            Value::TargetPath(p) => p.as_str().to_string(),
            Value::Number(n) => n.to_string(),
            Value::Boolean(b) => b.to_string(),
            _ => {
                return Err(EvalError::TypeError {
                    span: arg_span.clone(),
                    expected: "string | host-path | target-path | number | boolean".into(),
                    got: Box::new(arg.clone().into()),
                });
            }
        };
        Ok(Spanned::new(Value::String(s), span))
    };
    Function {
        args: vec!["arg".into()],
        env: empty_env(),
        body: FunctionBody::Native(NativeFunction::new("to_string", function)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rimu_meta::SourceId;
    use rimu_parse::parse_expression;

    fn span_with_source(source: SourceId) -> Span {
        Span::new(source, 0, 0)
    }

    /// Run `code` with the stdlib in scope and a source id whose parent is
    /// `/tmp` — `host_path("./x")` resolves to `/tmp/x`.
    fn eval_with_stdlib(code: &str) -> Result<Value, EvalError> {
        eval_in_source("/tmp/test.rimu", code)
    }

    /// Run `code` with the stdlib in scope, as the text of the file `source`.
    fn eval_in_source(source: &str, code: &str) -> Result<Value, EvalError> {
        let source = SourceId::from(source.to_string());
        let (Some(expr), errors) = parse_expression(code, source.clone()) else {
            panic!("parse failed");
        };
        assert_eq!(errors.len(), 0, "parse errors: {:?}", errors);

        let mut env = Environment::new();
        for (key, value) in create_stdlib() {
            env.insert(key, value);
        }
        let env = Rc::new(RefCell::new(env));

        rimu_eval::evaluate_expression(&expr, env).map(|v| v.into_inner())
    }

    #[test]
    fn host_path_resolves_against_source_dir() {
        let path_fn = host_path();
        let args = vec![Spanned::new(
            Value::String("./gitconfig".into()),
            span_with_source(SourceId::empty()),
        )];
        let span = span_with_source(SourceId::from("/plans/parent.rimu".to_string()));
        let result = rimu_eval::call(span, path_fn, &args).unwrap();
        let Value::HostPath(path) = result.into_inner() else {
            panic!("expected HostPath");
        };
        assert_eq!(path, PathBuf::from("/plans/gitconfig"));
    }

    #[test]
    fn host_path_errors_when_source_has_no_parent() {
        let path_fn = host_path();
        let args = vec![Spanned::new(
            Value::String("./foo".into()),
            span_with_source(SourceId::empty()),
        )];
        // SourceId::empty() is "" — PathBuf::from("").parent() is None.
        let span = span_with_source(SourceId::empty());
        let err = rimu_eval::call(span, path_fn, &args).unwrap_err();
        assert!(matches!(err, EvalError::TypeError { .. }));
    }

    #[test]
    fn host_path_plus_absolute_string_extends() {
        // Leading `/`s on the right are stripped so `+` always extends,
        // never replaces — avoids a string-concat footgun where a stray
        // leading `/` would silently drop the base.
        let actual = eval_with_stdlib(r#"host_path("./gitconfig") + "/sub""#).unwrap();
        assert_eq!(
            actual,
            Value::HostPath(PathBuf::from("/tmp/./gitconfig/sub"))
        );
    }

    #[test]
    fn host_path_plus_relative_string_extends_in_place() {
        // Note: PathBuf::join does not normalize "./" — the result keeps the
        // leading "./" from the input. Matches existing lusid semantics.
        let actual = eval_with_stdlib(r#"host_path("./dir") + "sub""#).unwrap();
        assert_eq!(actual, Value::HostPath(PathBuf::from("/tmp/./dir/sub")));
    }

    /// What `code` gives as a host path, by its text: two `PathBuf`s are equal
    /// by their parts, whichever separators stand between them.
    fn host_path_text(source: &str, code: &str) -> String {
        let Value::HostPath(path) = eval_in_source(source, code).unwrap() else {
            panic!("expected HostPath from {code}");
        };
        path.to_str().unwrap().to_string()
    }

    // Rests on Windows: `\` separates the parts of a path there alone.
    #[cfg(windows)]
    #[test]
    fn host_path_plus_string_with_a_leading_backslash_extends_on_windows() {
        for (code, expected) in [
            (r#"host_path("./dir") + "\\sub""#, r"/tmp\./dir\sub"),
            (
                r#"host_path("./dir") + "\\\\server\\share""#,
                r"/tmp\./dir\server\share",
            ),
            (r#"host_path("./dir") + "/\\sub""#, r"/tmp\./dir\sub"),
        ] {
            assert_eq!(host_path_text("/tmp/test.rimu", code), expected, "{code}");
        }
    }

    // Rests on Windows: a letter and `:` name a drive there alone.
    #[cfg(windows)]
    #[test]
    fn host_path_plus_string_that_names_a_drive_extends_on_windows() {
        for (code, expected) in [
            (r#"host_path("./dir") + "D:sub""#, r"/tmp\./dir\D:sub"),
            (r#"host_path("./dir") + "D:\\sub""#, r"/tmp\./dir\D:\sub"),
            (r#"host_path("./dir") + "\\D:sub""#, r"/tmp\./dir\D:sub"),
            (r#"host_path("./dir\\") + "D:sub""#, r"/tmp\./dir\D:sub"),
        ] {
            assert_eq!(host_path_text("/tmp/test.rimu", code), expected, "{code}");
        }
    }

    // Rests on Windows: `C:` is a drive there alone, and `C:x` is a path from
    // that drive's current directory, not from its root.
    #[cfg(windows)]
    #[test]
    fn drive_alone_as_host_path_plus_string_extends_from_its_root_on_windows() {
        for (code, expected) in [
            (r#"host_path("C:") + "\\Users""#, r"C:\Users"),
            (r#"host_path("C:") + "/Users""#, r"C:\Users"),
            (r#"host_path("C:") + "D:sub""#, r"C:\D:sub"),
            (r#"host_path("C:") + """#, "C:"),
        ] {
            assert_eq!(host_path_text("/tmp/test.rimu", code), expected, "{code}");
        }
    }

    // Rests on Windows: `\\?\` starts a verbatim path there alone, which is
    // what `std::fs::canonicalize` gives. A `/` in one is a character of a
    // name, so `+` has to write the string's own `/` as `\`.
    #[cfg(windows)]
    #[test]
    fn verbatim_host_path_plus_string_extends_by_its_parts_on_windows() {
        let source = r"\\?\C:\plans\test.rimu";
        assert_eq!(
            host_path_text(source, r#"host_path("./dir") + "/a/b""#),
            r"\\?\C:\plans\dir\a\b"
        );
    }

    // Rests on a system that is not Windows: `\` and `:` are characters of a
    // name there.
    #[cfg(not(windows))]
    #[test]
    fn host_path_plus_string_keeps_a_leading_backslash_and_a_drive_off_windows() {
        for (code, expected) in [
            (r#"host_path("./dir") + "\\sub""#, r"/tmp/./dir/\sub"),
            (r#"host_path("./dir") + "D:sub""#, "/tmp/./dir/D:sub"),
        ] {
            assert_eq!(host_path_text("/tmp/test.rimu", code), expected, "{code}");
        }
    }

    #[test]
    fn target_path_plus_string_joins() {
        // A leading `/` on the right is stripped so `+` always extends, matching
        // host_path's footgun-avoidance: a stray `/` should not silently drop
        // the base via the typed-path crate's "absolute right replaces left"
        // join semantics.
        let actual = eval_with_stdlib(r#"target_path("/etc") + "/foo""#).unwrap();
        assert_eq!(
            actual,
            Value::TargetPath(Utf8TypedPathBuf::from_unix("/etc/foo"))
        );
    }

    #[test]
    fn target_path_plus_relative_string_joins() {
        let actual = eval_with_stdlib(r#"target_path("/etc") + "foo""#).unwrap();
        assert_eq!(
            actual,
            Value::TargetPath(Utf8TypedPathBuf::from_unix("/etc/foo"))
        );
    }

    #[test]
    fn string_plus_target_path_drops_to_plain_string() {
        // The TODO note from wormfarm: a podman volume entry like
        // "<host>:/<container>" should not inherit the target-path type.
        let actual = eval_with_stdlib(r#""prefix:" + target_path("/etc")"#).unwrap();
        assert_eq!(actual, Value::String("prefix:/etc".into()));
    }

    #[test]
    fn to_string_renders_host_path() {
        let actual = eval_with_stdlib(r#"to_string(host_path("./foo"))"#).unwrap();
        // `host_path` joins by the rule of the system it runs on.
        let expected = if cfg!(windows) {
            r"/tmp\./foo"
        } else {
            "/tmp/./foo"
        };
        assert_eq!(actual, Value::String(expected.into()));
    }

    #[test]
    fn to_string_renders_target_path() {
        let actual = eval_with_stdlib(r#"to_string(target_path("/etc"))"#).unwrap();
        assert_eq!(actual, Value::String("/etc".into()));
    }

    /// What `target_path` gives for `path`, called as the stdlib's function.
    fn call_target_path(path: &str) -> Result<Value, EvalError> {
        let args = vec![Spanned::new(
            Value::String(path.into()),
            span_with_source(SourceId::empty()),
        )];
        rimu_eval::call(span_with_source(SourceId::empty()), target_path(), &args)
            .map(|value| value.into_inner())
    }

    #[test]
    fn target_path_holds_a_windows_path_as_windows_and_a_unix_path_as_unix() {
        // The text is compared, since two typed paths are equal by their
        // parts, whatever separators lie between them.
        for path in [
            r"C:\",
            r"C:\Users\me",
            r"d:\Program Files\a.b",
            // Held as written: no spelling is checked or changed.
            r"C:\Users\..\me\",
            r"C:\Users/me\\x",
        ] {
            let Value::TargetPath(held) = call_target_path(path).unwrap() else {
                panic!("expected TargetPath for {path:?}");
            };
            assert!(held.is_windows(), "{path:?}");
            assert_eq!(held.as_str(), path);
        }
        // A `\` or a drive after the first `/` is a character of a Unix name.
        for path in ["/", "/etc/foo", "/etc//../foo/", r"/srv/a\b", r"/C:\Users"] {
            let Value::TargetPath(held) = call_target_path(path).unwrap() else {
                panic!("expected TargetPath for {path:?}");
            };
            assert!(held.is_unix(), "{path:?}");
            assert_eq!(held.as_str(), path);
        }
    }

    #[test]
    fn target_path_rejects_a_string_of_neither_form_and_names_both() {
        for path in [
            "",
            "etc/foo",
            r"Users\me",
            // No root after the drive, or a root written with `/`.
            "C:",
            r"C:Users\me",
            "C:/Users/me",
            // No drive, a UNC path and a device path.
            r"\Users\me",
            r"\\server\share\me",
            r"\\?\C:\Users\me",
            // A drive is one ASCII letter.
            r"1:\Users",
            r"CD:\Users",
            r"é:\Users",
        ] {
            let Err(EvalError::TypeError { expected, got, .. }) = call_target_path(path) else {
                panic!("expected a TypeError for {path:?}");
            };
            assert_eq!(
                expected,
                r"absolute path: a Unix path, which starts with '/', or a Windows path, which starts with a drive's root such as 'C:\'",
                "{path:?}"
            );
            assert_eq!(*got, SerdeValue::String(path.into()));
        }
    }

    #[test]
    fn windows_target_path_plus_string_extends_with_one_backslash() {
        // Rimu source: `\\` in a string is one `\`.
        for (code, expected) in [
            // No leading separator, and one of each kind.
            (r#"target_path("C:\\Users") + "me""#, r"C:\Users\me"),
            (r#"target_path("C:\\Users") + "\\me""#, r"C:\Users\me"),
            (r#"target_path("C:\\Users") + "/me""#, r"C:\Users\me"),
            // Every leading separator goes, of either kind.
            (r#"target_path("C:\\Users") + "\\\\me""#, r"C:\Users\me"),
            (r#"target_path("C:\\Users") + "/\\/me""#, r"C:\Users\me"),
            // A path that ends in a separator gets no second one.
            (r#"target_path("C:\\") + "Users""#, r"C:\Users"),
            (r#"target_path("C:\\") + "\\Users""#, r"C:\Users"),
            (r#"target_path("C:\\Users/") + "me""#, r"C:\Users/me"),
            // Past its leading separators the string is kept as written.
            (r#"target_path("C:\\Users") + "a\\b""#, r"C:\Users\a\b"),
            (r#"target_path("C:\\Users") + "a/b\\""#, r"C:\Users\a/b\"),
            // A string that names a drive extends the path too.
            (r#"target_path("C:\\Users") + "D:\\me""#, r"C:\Users\D:\me"),
            (r#"target_path("C:\\Users") + "D:me""#, r"C:\Users\D:me"),
            // Nothing to add leaves the path as it was.
            (r#"target_path("C:\\Users") + """#, r"C:\Users"),
            (r#"target_path("C:\\Users") + "\\""#, r"C:\Users"),
        ] {
            let Value::TargetPath(actual) = eval_with_stdlib(code).unwrap() else {
                panic!("expected TargetPath for {code}");
            };
            assert!(actual.is_windows(), "{code}");
            assert_eq!(actual.as_str(), expected, "{code}");
        }
    }

    #[test]
    fn unix_target_path_plus_string_keeps_a_leading_backslash() {
        // A `\` is a character of a Unix name, so only `/` is stripped.
        let Value::TargetPath(actual) =
            eval_with_stdlib(r#"target_path("/etc") + "\\foo""#).unwrap()
        else {
            panic!("expected TargetPath");
        };
        assert!(actual.is_unix());
        assert_eq!(actual.as_str(), r"/etc/\foo");
    }

    #[test]
    fn windows_target_path_prints_and_goes_to_serde_as_written() {
        let path = eval_with_stdlib(r#"target_path("C:\\Users\\me")"#).unwrap();
        assert_eq!(path.to_string(), r"C:\Users\me");
        assert_eq!(
            SerdeValue::from(path),
            SerdeValue::String(r"C:\Users\me".into())
        );

        let actual = eval_with_stdlib(r#"to_string(target_path("C:\\Users\\me"))"#).unwrap();
        assert_eq!(actual, Value::String(r"C:\Users\me".into()));

        let actual = eval_with_stdlib(r#""prefix:" + target_path("C:\\Users\\me")"#).unwrap();
        assert_eq!(actual, Value::String(r"prefix:C:\Users\me".into()));
    }

    #[test]
    fn path_plus_path_errors() {
        let err = eval_with_stdlib(r#"host_path("./a") + target_path("/b")"#).unwrap_err();
        assert!(matches!(err, EvalError::TypeError { .. }));
    }
}
