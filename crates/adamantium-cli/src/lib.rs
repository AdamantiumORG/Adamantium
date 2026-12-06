#![allow(dead_code)]

#[allow(dead_code)]
mod types {
    pub use adamantium_types::*;
}
#[cfg(test)]
mod codegen;
mod diagnostics;
mod syntax;
mod typed;

/// Exercises the complete source frontend without performing file-system or
/// native-toolchain operations. Fuzz targets use this stable boundary.
pub fn check_frontend_input(source: &str, professional: bool) -> Result<(), String> {
    if professional {
        syntax::validate_professional(source)?;
    }
    syntax::parse_modules_with_mode(&[(String::new(), source.to_owned())], professional).map(drop)
}

#[derive(Debug)]
pub struct FrontendFailure {
    pub message: String,
    pub diagnostics: Vec<adamantium_diagnostics::Diagnostic>,
}

/// Returns structured lexical, recovery and semantic-parser diagnostics while
/// preserving legacy failure text for contexts not yet migrated.
pub fn diagnose_frontend_input(source: &str, professional: bool) -> Result<(), FrontendFailure> {
    diagnose_input(source, professional).map(drop)
}

/// Analyze source without file I/O and return structured warnings on success.
pub fn diagnose_input(
    source: &str,
    professional: bool,
) -> Result<Vec<adamantium_diagnostics::Diagnostic>, FrontendFailure> {
    let diagnostics = adamantium_compiler::frontend_diagnostics(source);
    if !diagnostics.is_empty() {
        return Err(FrontendFailure {
            message: "source contains frontend errors".into(),
            diagnostics,
        });
    }
    if professional {
        syntax::validate_professional(source).map_err(|message| FrontendFailure {
            message,
            diagnostics: Vec::new(),
        })?;
    }
    let report = syntax::DiagnosticReport::default();
    let sources = [(String::new(), source.to_owned())];
    let result = syntax::parse_modules_with_report(&sources, professional, &report);
    let parsed = result.map_err(|message| FrontendFailure {
        message,
        diagnostics: report
            .into_inner()
            .map(|located| located.diagnostic)
            .into_iter()
            .collect(),
    })?;
    typed::check_module_diagnostic(&parsed, &sources).map_err(|located| FrontendFailure {
        message: located.diagnostic.message.clone(),
        diagnostics: vec![located.diagnostic],
    })?;
    Ok(diagnostics::warning_reports(&parsed)
        .into_iter()
        .map(|warning| warning.diagnostic)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbitrary_user_input_never_panics_the_frontend() {
        let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789_{}()[];:=,+-*/%!<>|&$\"\n\0\xff";
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        for case in 0..10_000 {
            state ^= state << 7;
            state ^= state >> 9;
            state ^= state << 8;
            let length = (state as usize % 128) + 1;
            let mut bytes = Vec::with_capacity(length);
            for _ in 0..length {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                bytes.push(alphabet[state as usize % alphabet.len()]);
            }
            let source = String::from_utf8_lossy(&bytes);
            for professional in [false, true] {
                let result = std::panic::catch_unwind(|| {
                    let _ = check_frontend_input(&source, professional);
                });
                assert!(result.is_ok(), "frontend panicked for corpus case {case}");
            }
        }
    }
}

#[cfg(test)]
mod diagnostic_tests {
    #[test]
    fn missing_variable_name_suggests_a_placeholder_without_automatic_application() {
        let source = "fun main() { var = 10; }";
        let failure = super::diagnose_input(source, false).unwrap_err();
        assert_eq!(failure.diagnostics.len(), 1);
        assert_eq!(failure.diagnostics[0].code, "E113");
        let suggestions = &failure.diagnostics[0].suggestions;
        assert_eq!(
            suggestions[0].applicability,
            adamantium_diagnostics::Applicability::HasPlaceholders
        );
        assert_eq!(
            adamantium_diagnostics::apply_machine_applicable(source, suggestions).unwrap(),
            source
        );
        let fixed = suggestions[0].apply(source).unwrap();
        super::diagnose_input(&fixed, false).unwrap();
    }

    #[test]
    fn alias_source_typo_replaces_the_source_name() {
        let source = "fun main() { var source = 1; var alias = sourc.as_variable; }";
        let failure = super::diagnose_input(source, false).unwrap_err();
        let fixed = failure.diagnostics[0].suggestions[0].apply(source).unwrap();
        assert_eq!(
            fixed,
            "fun main() { var source = 1; var alias = source.as_variable; }"
        );
    }

    #[test]
    fn duplicate_alias_labels_the_alias_declaration() {
        let source =
            "fun main() { var source = 1; var alias = source.as_variable; var alias = 2; }";
        let failure = super::diagnose_input(source, false).unwrap_err();
        let span = failure.diagnostics[0].secondary[0].span;
        assert_eq!(span.start as usize, source.find("var alias").unwrap());
    }

    #[test]
    fn extra_semicolon_has_a_safe_deletion_edit() {
        let source = "fun main() { var _value = 1;; }";
        let failure = super::diagnose_frontend_input(source, false).unwrap_err();
        assert_eq!(failure.diagnostics.len(), 1);
        assert_eq!(failure.diagnostics[0].code, "E112");
        let fixed = failure.diagnostics[0].suggestions[0].apply(source).unwrap();
        assert_eq!(fixed, "fun main() { var _value = 1; }");
        super::check_frontend_input(&fixed, false).unwrap();
    }

    #[test]
    fn structured_frontend_report_retains_scoped_suggestions() {
        let source = "fun main() { var username = \"adam\"; print.newline(usernme); }";
        let failure = super::diagnose_frontend_input(source, false).unwrap_err();
        assert_eq!(failure.diagnostics.len(), 1);
        assert_eq!(failure.diagnostics[0].code, "E201");
        assert_eq!(
            failure.diagnostics[0].suggestions[0].edits[0].replacement,
            "username"
        );
    }
}

#[cfg(test)]
mod report_tests {
    #[test]
    fn complete_report_includes_warnings_and_type_errors() {
        let warnings = super::diagnose_input("fun main() { var unused = 1; }", false).unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0].severity,
            adamantium_diagnostics::Severity::Warning
        );
        let failure =
            super::diagnose_input("fun main() { var value = 1; value = \"wrong\"; }", false)
                .unwrap_err();
        assert_eq!(failure.diagnostics.len(), 1);
        assert_eq!(failure.diagnostics[0].code, "E300");
    }
}
