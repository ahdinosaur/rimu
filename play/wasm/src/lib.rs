use std::{cell::RefCell, rc::Rc};

use rimu::{create_stdlib, evaluate, Environment, ErrorReport, SerdeValue, SourceId, Span, Value};
use serde::Serialize;
use serde_wasm_bindgen::{Error as SerdeWasmError, Serializer as WasmSerializer};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn init() {
    // When the `console_error_panic_hook` feature is enabled, we can call the
    // `set_panic_hook` function at least once during initialization, and then
    // we will get better error messages if our code ever panics.
    //
    // For more details see
    // https://github.com/rustwasm/console_error_panic_hook#readme
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub enum Format {
    Json = "json",
    Yaml = "yaml",
    Toml = "toml",
}

#[wasm_bindgen]
pub fn render(code: &str, source_id: &str, format: Format) -> Result<String, JsValue> {
    let source_id = source_id.parse().unwrap();

    let (block, errors) = rimu::parse(code, source_id);

    let Some(block) = block else {
        let reports: Vec<ErrorReport> = errors.into_iter().map(Into::into).collect::<Vec<_>>();
        return Err(to_js_value(&EditorReports::new(code, reports))?);
    };

    let stdlib = create_stdlib();
    let env = Environment::from_object(&stdlib, None).unwrap();
    let env = Rc::new(RefCell::new(env));
    let value = match evaluate(&block, env) {
        Ok(value) => value,
        Err(error) => {
            let reports: Vec<ErrorReport> = vec![error.into()];
            return Err(to_js_value(&EditorReports::new(code, reports))?);
        }
    };
    let value: Value = value.into_inner();
    let value: SerdeValue = value.into();

    let output: Result<String, OutputFormatError> = match format {
        Format::Json => serde_json::to_string_pretty(&value).map_err(OutputFormatError::new),
        Format::Yaml => serde_yaml::to_string(&value).map_err(OutputFormatError::new),
        Format::Toml => toml::to_string_pretty(&value).map_err(OutputFormatError::new),
        _ => panic!("Unexpected format!"),
    };

    match output {
        Ok(output) => Ok(output),
        Err(error) => Err(to_js_value(&error)?),
    }
}

pub fn to_js_value<T: serde::ser::Serialize + ?Sized>(
    value: &T,
) -> Result<JsValue, SerdeWasmError> {
    value.serialize(&WasmSerializer::json_compatible())
}

#[derive(Serialize)]
pub struct OutputFormatError {
    pub message: String,
}

impl OutputFormatError {
    fn new<E: ToString>(error: E) -> Self {
        Self {
            message: error.to_string(),
        }
    }
}

/// Error reports as the playground's editor reads them.
///
/// A [`Span`] is a byte range of the source. The editor is CodeMirror, whose
/// positions count UTF-16 code units, as a JavaScript string's indices do. So
/// the spans are converted here, where the source is at hand. The shape is
/// that of [`rimu::ErrorReports`], so only the numbers differ.
#[derive(Serialize)]
struct EditorReports {
    reports: Vec<EditorReport>,
}

#[derive(Serialize)]
struct EditorReport {
    span: EditorSpan,
    message: String,
    labels: Vec<(EditorSpan, String)>,
    notes: Vec<String>,
}

/// A range of the source in UTF-16 code units.
#[derive(Serialize)]
struct EditorSpan {
    source: SourceId,
    start: usize,
    end: usize,
}

impl EditorReports {
    fn new(code: &str, reports: Vec<ErrorReport>) -> Self {
        let reports = reports
            .into_iter()
            .map(|report| EditorReport {
                span: EditorSpan::new(code, &report.span),
                message: report.message,
                labels: report
                    .labels
                    .into_iter()
                    .map(|(span, label)| (EditorSpan::new(code, &span), label))
                    .collect(),
                notes: report.notes,
            })
            .collect();
        Self { reports }
    }
}

impl EditorSpan {
    fn new(code: &str, span: &Span) -> Self {
        Self {
            source: span.source(),
            start: utf16_offset(code, span.start()),
            end: utf16_offset(code, span.end()),
        }
    }
}

/// The number of UTF-16 code units in `code` before the byte at `byte_offset`.
fn utf16_offset(code: &str, byte_offset: usize) -> usize {
    debug_assert!(code.is_char_boundary(byte_offset));
    code.char_indices()
        .take_while(|&(index, _)| index < byte_offset)
        .map(|(_, c)| c.len_utf16())
        .sum()
}

#[cfg(test)]
mod tests {
    use rimu::{ErrorReport, ErrorReports, SourceId};

    use super::{utf16_offset, EditorReports};

    fn parse_reports(code: &str) -> Vec<ErrorReport> {
        let (_block, errors) = rimu::parse(code, SourceId::empty());
        errors.into_iter().map(Into::into).collect()
    }

    /// The text a range of UTF-16 code units names, as the editor reads it.
    fn utf16_slice(code: &str, start: usize, end: usize) -> String {
        let units: Vec<u16> = code.encode_utf16().collect();
        String::from_utf16(&units[start..end]).unwrap()
    }

    // `é` is two bytes, one character and one UTF-16 unit, and `𝄞` is four
    // bytes, one character and two UTF-16 units.
    #[test]
    fn utf16_offset_counts_code_units() {
        let code = "é𝄞c";
        assert_eq!(utf16_offset(code, 0), 0);
        assert_eq!(utf16_offset(code, "é".len()), 1);
        assert_eq!(utf16_offset(code, "é𝄞".len()), 3);
        assert_eq!(utf16_offset(code, code.len()), 4);
    }

    #[test]
    fn editor_span_names_error_text_after_multibyte_chars() {
        let code = "a: \"é𝄞\"\nb: \"𝄞é\" + )\n";
        let reports = EditorReports::new(code, parse_reports(code)).reports;

        assert_eq!(reports.len(), 1);
        let span = &reports[0].span;
        assert_eq!(utf16_slice(code, span.start, span.end), ")");
        for (span, _label) in &reports[0].labels {
            assert_eq!(utf16_slice(code, span.start, span.end), ")");
        }
    }

    #[test]
    fn editor_span_at_end_of_input_is_at_utf16_length() {
        let code = "a: \"é𝄞\"\nb:";
        let reports = EditorReports::new(code, parse_reports(code)).reports;

        assert_eq!(reports.len(), 1);
        let span = &reports[0].span;
        let len = code.encode_utf16().count();
        assert_eq!((span.start, span.end), (len, len));
    }

    // The playground's JavaScript reads the shape `rimu::ErrorReports` has.
    #[test]
    fn editor_reports_serialize_as_error_reports() {
        let code = "a: 1 + )\n";
        let reports = parse_reports(code);
        assert_eq!(reports.len(), 1);

        let expected = serde_json::to_value(ErrorReports::from(reports.clone())).unwrap();
        let actual = serde_json::to_value(EditorReports::new(code, reports)).unwrap();
        assert_eq!(actual, expected);
    }
}
