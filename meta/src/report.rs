use ariadne::{Config, IndexType, Label, Report, ReportKind, Source};
use serde::{Deserialize, Serialize};

use crate::{SourceId, Span};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorReport {
    pub span: Span,
    pub message: String,
    pub labels: Vec<(Span, String)>,
    pub notes: Vec<String>,
}

impl ErrorReport {
    pub fn display(&self, source: &str, source_id: SourceId) {
        self.build(Config::default())
            .eprint((source_id, Source::from(source)))
            .unwrap();
    }

    fn build(&self, config: Config) -> Report<'_, Span> {
        let mut report =
            Report::build(ReportKind::Error, self.span.clone()).with_message(self.message.clone());

        for (i, (span, msg)) in self.labels.clone().into_iter().enumerate() {
            report = report.with_label(Label::new(span).with_message(msg).with_order(i as i32));
        }

        for note in &self.notes {
            report = report.with_note(note);
        }

        // A span is a byte range, and ariadne reads one as a range of
        // characters unless told.
        report
            .with_config(config.with_compact(false).with_index_type(IndexType::Byte))
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorReports {
    pub reports: Vec<ErrorReport>,
}

impl From<Vec<ErrorReport>> for ErrorReports {
    fn from(reports: Vec<ErrorReport>) -> Self {
        ErrorReports { reports }
    }
}

#[cfg(test)]
mod tests {
    use ariadne::{Config, Source};

    use crate::{SourceId, Span};

    use super::ErrorReport;

    fn print(report: &ErrorReport, source: &str) -> String {
        let mut output = Vec::new();
        report
            .build(Config::default().with_color(false))
            .write((SourceId::empty(), Source::from(source)), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The column, counted in characters, of the first character of `line`
    /// that `find` accepts.
    fn column(line: &str, find: impl Fn(char) -> bool) -> usize {
        line.chars().position(find).unwrap()
    }

    // `é` is two bytes, one character and one UTF-16 unit, and `𝄞` is four
    // bytes, one character and two UTF-16 units. Each is one column wide.
    #[test]
    fn report_points_at_byte_span_after_multibyte_chars() {
        let source = "a: \"é𝄞\"\nb: \"𝄞é\" + oops\n";
        let start = source.find("oops").unwrap();
        let span = Span::new(SourceId::empty(), start, start + "oops".len());
        let report = ErrorReport {
            span: span.clone(),
            message: "Unexpected".into(),
            labels: vec![(span, "here".into())],
            notes: vec![],
        };

        let output = print(&report, source);
        let lines: Vec<&str> = output.lines().collect();

        // The header names the line and the column, each counted from one.
        assert!(lines[1].contains(":2:11 "), "{}", output);

        let source_line = lines
            .iter()
            .position(|line| line.contains("+ oops"))
            .unwrap();
        let underline = lines[source_line + 1];
        assert_eq!(
            column(underline, |c| c == '─' || c == '┬'),
            column(lines[source_line], |c| c == 'o'),
            "{}",
            output
        );
        assert_eq!(
            underline.chars().filter(|&c| c == '─' || c == '┬').count(),
            4
        );
    }
}
