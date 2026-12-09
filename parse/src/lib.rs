use rimu_ast::{SpannedBlock, SpannedExpression};
use rimu_meta::{SourceId, Span};

mod compiler;
mod error;
mod lexer;
mod token;

pub use crate::error::Error;
pub(crate) use compiler::{compile_block, compile_expression};
pub(crate) use lexer::{tokenize_block, tokenize_expression};
pub(crate) use token::{SpannedToken, Token};

pub fn parse_expression(code: &str, source: SourceId) -> (Option<SpannedExpression>, Vec<Error>) {
    let mut errors = Vec::new();

    let eoi = Span::new(source.clone(), code.len(), code.len());

    let (tokens, lex_errors) = tokenize_expression(code, source.clone());
    errors.append(&mut lex_errors.into_iter().map(Error::Lexer).collect());

    let Some(tokens) = tokens else {
        return (None, errors);
    };

    let (output, compile_errors) = compile_expression(tokens, eoi);
    errors.append(&mut compile_errors.into_iter().map(Error::Compiler).collect());

    (output, errors)
}

pub fn parse_block(code: &str, source: SourceId) -> (Option<SpannedBlock>, Vec<Error>) {
    let mut errors = Vec::new();

    let eoi = Span::new(source.clone(), code.len(), code.len());

    let (tokens, lex_errors) = tokenize_block(code, source.clone());
    errors.append(&mut lex_errors.into_iter().map(Error::Lexer).collect());

    let Some(tokens) = tokens else {
        return (None, errors);
    };

    let (output, compile_errors) = compile_block(tokens, eoi);
    errors.append(&mut compile_errors.into_iter().map(Error::Compiler).collect());

    (output, errors)
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use pretty_assertions::assert_eq;
    use rimu_ast::{BinaryOperator, Block, Expression, SpannedBlock, SpannedExpression};
    use rimu_meta::{ErrorReport, SourceId, Span, Spanned};

    use crate::{parse_block, parse_expression, Error};

    fn span(range: Range<usize>) -> Span {
        Span::new(SourceId::empty(), range.start, range.end)
    }

    fn test_block(code: &str) -> (Option<SpannedBlock>, Vec<Error>) {
        parse_block(code, SourceId::empty())
    }

    fn test_expression(code: &str) -> (Option<SpannedExpression>, Vec<Error>) {
        parse_expression(code, SourceId::empty())
    }

    #[test]
    fn expr_arithmetic() {
        let (actual_expr, errors) = test_expression("x + y * (z / w)");

        let expected_expr = Some(Spanned::new(
            Expression::Binary {
                left: Box::new(Spanned::new(Expression::Identifier("x".into()), span(0..1))),
                right: Box::new(Spanned::new(
                    Expression::Binary {
                        left: Box::new(Spanned::new(
                            Expression::Identifier("y".into()),
                            span(4..5),
                        )),
                        right: Box::new(Spanned::new(
                            Expression::Binary {
                                left: Box::new(Spanned::new(
                                    Expression::Identifier("z".into()),
                                    span(9..10),
                                )),
                                right: Box::new(Spanned::new(
                                    Expression::Identifier("w".into()),
                                    span(13..14),
                                )),
                                operator: BinaryOperator::Divide,
                            },
                            span(8..15),
                        )),
                        operator: BinaryOperator::Multiply,
                    },
                    span(4..15),
                )),
                operator: BinaryOperator::Add,
            },
            span(0..15),
        ));

        assert_eq!(actual_expr, expected_expr);
        assert_eq!(errors.len(), 0);
    }

    #[test]
    fn block_misc() {
        let (actual_block, errors) = test_block(
            "
a:
  b:
    - c + d
    - e: f
  g: h
",
        );

        let expected_block = Some(Spanned::new(
            Block::Object(vec![(
                Spanned::new("a".into(), span(1..2)),
                Spanned::new(
                    Block::Object(vec![
                        (
                            Spanned::new("b".into(), span(6..7)),
                            Spanned::new(
                                Block::List(vec![
                                    Spanned::new(
                                        Block::Expression(Expression::Binary {
                                            left: Box::new(Spanned::new(
                                                Expression::Identifier("c".into()),
                                                span(15..16),
                                            )),
                                            right: Box::new(Spanned::new(
                                                Expression::Identifier("d".into()),
                                                span(19..20),
                                            )),
                                            operator: BinaryOperator::Add,
                                        }),
                                        span(15..20),
                                    ),
                                    Spanned::new(
                                        Block::Object(vec![(
                                            Spanned::new("e".into(), span(27..28)),
                                            Spanned::new(
                                                Block::Expression(Expression::Identifier(
                                                    "f".into(),
                                                )),
                                                span(30..31),
                                            ),
                                        )]),
                                        span(27..32),
                                    ),
                                ]),
                                span(13..34),
                            ),
                        ),
                        (
                            Spanned::new("g".into(), span(34..35)),
                            Spanned::new(
                                Block::Expression(Expression::Identifier("h".into())),
                                span(37..38),
                            ),
                        ),
                    ]),
                    span(6..39),
                ),
            )]),
            span(1..39),
        ));

        assert_eq!(actual_block, expected_block);
        assert_eq!(errors.len(), 0);
    }

    #[test]
    fn block_with_comments() {
        let (actual_block, errors) = test_block(
            "
# greet the world
a:
  # nested comment
  b: c # trailing comment
",
        );

        let expected_block = Some(Spanned::new(
            Block::Object(vec![(
                Spanned::new("a".into(), span(19..20)),
                Spanned::new(
                    Block::Object(vec![(
                        Spanned::new("b".into(), span(43..44)),
                        Spanned::new(
                            Block::Expression(Expression::Identifier("c".into())),
                            span(46..47),
                        ),
                    )]),
                    span(43..67),
                ),
            )]),
            span(19..67),
        ));

        assert_eq!(actual_block, expected_block);
        assert_eq!(errors.len(), 0);
    }

    #[test]
    fn expr_with_comment() {
        let (actual_expr, errors) = test_expression("x + y # add them");

        let expected_expr = Some(Spanned::new(
            Expression::Binary {
                left: Box::new(Spanned::new(Expression::Identifier("x".into()), span(0..1))),
                right: Box::new(Spanned::new(Expression::Identifier("y".into()), span(4..5))),
                operator: BinaryOperator::Add,
            },
            span(0..5),
        ));

        assert_eq!(actual_expr, expected_expr);
        assert_eq!(errors.len(), 0);
    }

    // The sources below hold `é`, two bytes, one character and one UTF-16
    // unit, and `𝄞`, four bytes, one character and two UTF-16 units. So a
    // count of bytes, of characters and of UTF-16 units each gives a
    // different offset for whatever follows them.

    #[test]
    fn block_span_is_byte_range() {
        let source = "a: \"é𝄞\"\nb: \"𝄞é\" + c\n";
        let (block, errors) = test_block(source);
        assert_eq!(errors.len(), 0);

        let block = block.unwrap();
        let Block::Object(entries) = block.inner() else {
            panic!("expected an object, found {:?}", block);
        };

        let (key, value) = &entries[0];
        assert_eq!(&source[key.span().range()], "a");
        assert_eq!(&source[value.span().range()], "\"é𝄞\"");

        let (key, value) = &entries[1];
        assert_eq!(&source[key.span().range()], "b");
        assert_eq!(&source[value.span().range()], "\"𝄞é\" + c");
        let Block::Expression(Expression::Binary { left, right, .. }) = value.inner() else {
            panic!("expected a binary expression, found {:?}", value);
        };
        assert_eq!(&source[left.span().range()], "\"𝄞é\"");
        assert_eq!(&source[right.span().range()], "c");
    }

    #[test]
    fn block_error_span_is_byte_range() {
        let source = "a: \"é𝄞\"\nb: \"𝄞é\" + )\n";
        let (_block, errors) = test_block(source);

        let reports: Vec<ErrorReport> = errors.into_iter().map(Into::into).collect();
        assert_eq!(reports.len(), 1);
        assert_eq!(&source[reports[0].span.range()], ")");
    }

    #[test]
    fn expr_span_is_byte_range() {
        let source = "\"é𝄞\" + c";
        let (expr, errors) = test_expression(source);
        assert_eq!(errors.len(), 0);

        let expr = expr.unwrap();
        assert_eq!(&source[expr.span().range()], source);
        let Expression::Binary { left, right, .. } = expr.inner() else {
            panic!("expected a binary expression, found {:?}", expr);
        };
        assert_eq!(&source[left.span().range()], "\"é𝄞\"");
        assert_eq!(&source[right.span().range()], "c");
    }

    #[test]
    fn expr_lexer_error_span_is_byte_range() {
        let source = "\"é𝄞\" ~ c";
        let (_expr, errors) = test_expression(source);

        let reports: Vec<ErrorReport> = errors.into_iter().map(Into::into).collect();
        // The lexer's error comes first. The compiler adds its own, over the
        // tokens the lexer recovered.
        assert_eq!(&source[reports[0].span.range()], "~");
    }

    #[test]
    fn expr_end_of_input_error_is_at_byte_length() {
        let source = "\"é𝄞\" +";
        let (_expr, errors) = test_expression(source);

        let reports: Vec<ErrorReport> = errors.into_iter().map(Into::into).collect();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].span.range(), source.len()..source.len());
    }

    #[test]
    fn block_end_of_input_error_is_at_byte_length() {
        // No line follows the key, so the compiler runs out of tokens.
        let source = "a: \"é𝄞\"\nb:";
        let (_block, errors) = test_block(source);

        let reports: Vec<ErrorReport> = errors.into_iter().map(Into::into).collect();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].span.range(), source.len()..source.len());
    }
}
