static JSON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_json(enabled: bool) {
    JSON.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

fn json_enabled() -> bool {
    JSON.load(std::sync::atomic::Ordering::Relaxed)
}

static COLOR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_color(enabled: bool) {
    COLOR.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn warning_text(warning: &str) -> String {
    if COLOR.load(std::sync::atomic::Ordering::Relaxed) {
        format!("\x1b[33m{warning}\x1b[0m")
    } else {
        warning.to_owned()
    }
}

use crate::syntax::{Call, Expr, Program, Statement};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const ERROR_SEPARATOR: &str = "\n\u{1e}\n";

pub fn multiple_errors(errors: Vec<String>) -> String {
    errors.join(ERROR_SEPARATOR)
}

pub fn render_errors(errors: &str) -> String {
    errors
        .split(ERROR_SEPARATOR)
        .map(render_error)
        .collect::<Vec<_>>()
        .join(if json_enabled() { "\n" } else { "\n\n" })
}

fn render_error(error: &str) -> String {
    if json_enabled()
        && serde_json::from_str::<serde_json::Value>(error)
            .is_ok_and(|record| record["type"] == "diagnostic" && record["version"] == 1)
    {
        return error.to_owned();
    }
    if json_enabled() {
        let location = source_location(error);
        let message = location.map_or(error, |(_, _, _, message)| message);
        let (code, _) = classify(message);
        let (path, line, column) =
            location.map_or(("", 1, 1), |(path, line, column, _)| (path, line, column));
        let source = std::fs::read_to_string(path).unwrap_or_default();
        let offset = source
            .split_inclusive('\n')
            .take(line.saturating_sub(1))
            .map(str::len)
            .sum::<usize>()
            + source
                .lines()
                .nth(line.saturating_sub(1))
                .unwrap_or("")
                .char_indices()
                .nth(column.saturating_sub(1))
                .map_or(0, |(offset, _)| offset);
        let mut diagnostic = adamantium_diagnostics::Diagnostic::error(
            code,
            message,
            adamantium_ir::Span::empty_at(offset as u32),
        );
        if let Some(help) = suggestion(message) {
            diagnostic.help = Some(help.into());
        }
        return adamantium_diagnostics::Renderer::new(path, &source, false)
            .render_json(&diagnostic);
    }
    if error.starts_with("error[") || error.starts_with("warning[") {
        return error.to_owned();
    }
    let location = source_location(error);
    let diagnostic_message = location.map_or(error, |(_, _, _, message)| message);
    let (code, context) = classify(diagnostic_message);
    let mut rendered = format!("error[{code}]: {error}");
    if let Some((path, line, column, message)) = location {
        rendered = format!("error[{code}]: {message}\n  --> {path}:{line}:{column}");
        if let Ok(source) = std::fs::read_to_string(path)
            && let Some(text) = source.lines().nth(line.saturating_sub(1))
        {
            rendered.push_str(&format!(
                "\n   |\n{line:>3} | {text}\n   | {}^",
                " ".repeat(column.saturating_sub(1))
            ));
        }
    }
    rendered.push_str(&format!("\n   = context: {context}"));
    if let Some(help) = suggestion(diagnostic_message) {
        rendered.push_str(&format!("\n   = help: {help}"));
    }
    rendered
}

pub fn render_diagnostics(
    diagnostics: &[adamantium_diagnostics::Diagnostic],
    path: &Path,
    source: &str,
) -> Vec<String> {
    let path = path.display().to_string();
    let renderer = adamantium_diagnostics::Renderer::new(&path, source, false);
    diagnostics
        .iter()
        .map(|diagnostic| render_indexed(diagnostic, &renderer))
        .collect()
}

pub fn render_diagnostic(
    diagnostic: &adamantium_diagnostics::Diagnostic,
    path: &Path,
    source: &str,
) -> String {
    let path = path.display().to_string();
    render_indexed(
        diagnostic,
        &adamantium_diagnostics::Renderer::new(&path, source, false),
    )
}

pub fn render_indexed(
    diagnostic: &adamantium_diagnostics::Diagnostic,
    renderer: &adamantium_diagnostics::Renderer<'_>,
) -> String {
    if json_enabled() {
        return renderer.render_json(diagnostic);
    }
    format!(
        "{}\n   = context: {}",
        renderer.render(diagnostic),
        diagnostic_stage_name(diagnostic.stage)
    )
}

fn diagnostic_stage_name(stage: adamantium_diagnostics::Stage) -> &'static str {
    match stage {
        adamantium_diagnostics::Stage::Lexing => "lexical analysis",
        adamantium_diagnostics::Stage::Parsing => "syntax analysis",
        adamantium_diagnostics::Stage::NameResolution => "name and access resolution",
        adamantium_diagnostics::Stage::TypeChecking => "type checking",
        adamantium_diagnostics::Stage::SemanticAnalysis => "semantic analysis",
        adamantium_diagnostics::Stage::Project => "project configuration",
        adamantium_diagnostics::Stage::Package => "package management",
    }
}

fn classify(error: &str) -> (&'static str, &'static str) {
    let lower = error.to_ascii_lowercase();
    if lower.contains("internal compiler error") {
        ("E900", "compiler invariant")
    } else if lower.contains("settings.toml")
        || lower.contains("project.toml")
        || lower.contains("requirement.toml")
    {
        ("E400", "project configuration")
    } else if lower.contains("nasm") || lower.contains("linker") || lower.contains("build tools") {
        ("E500", "native toolchain")
    } else if lower.contains("convert") || lower.contains("type") || lower.contains("arithmetic") {
        ("E300", "type checking")
    } else if lower.contains("import")
        || lower.contains("module")
        || lower.contains("declared")
        || lower.contains("private")
        || lower.contains("access")
        || lower.contains("alias")
    {
        ("E200", "name and access resolution")
    } else if lower.contains("expected")
        || lower.contains("unterminated")
        || lower.contains("unexpected")
        || lower.contains("invalid character")
    {
        ("E100", "syntax analysis")
    } else {
        ("E000", "compiler operation")
    }
}

fn suggestion(error: &str) -> Option<&'static str> {
    let lower = error.to_ascii_lowercase();
    if lower.contains("internal compiler error") {
        Some("report the source file and compiler version so this compiler bug can be reproduced")
    } else if lower.contains("expected ';'") || lower.contains("expected symbol(';')") {
        Some("add `;` at the end of the statement")
    } else if lower.contains("must declare fun main") {
        Some("add `fun main() { }` to code/main.ad")
    } else if lower.contains("not initialized") {
        Some("assign a value before reading this variable")
    } else if lower.contains("private") {
        Some("make the symbol public or access it from its defining module")
    } else if lower.contains("convert") {
        Some("use a compatible value or an explicit supported `.as(Type)` conversion")
    } else if lower.contains("could not load module") {
        Some("check the `pack` path and the corresponding `.ad` file")
    } else {
        None
    }
}

fn source_location(error: &str) -> Option<(&str, usize, usize, &str)> {
    for (first, _) in error.match_indices(':') {
        let after_first = &error[first + 1..];
        let second_relative = after_first.find(':')?;
        let line = after_first[..second_relative].parse::<usize>().ok();
        let after_second = &after_first[second_relative + 1..];
        let third_relative = after_second.find(':')?;
        let column = after_second[..third_relative].parse::<usize>().ok();
        if let (Some(line), Some(column)) = (line, column) {
            return Some((
                &error[..first],
                line,
                column,
                after_second[third_relative + 1..].trim(),
            ));
        }
    }
    None
}

pub struct Warning {
    pub position: crate::syntax::Position,
    pub diagnostic: adamantium_diagnostics::Diagnostic,
}

impl Warning {
    fn new(
        position: crate::syntax::Position,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            position,
            diagnostic: adamantium_diagnostics::Diagnostic::at_stage(
                adamantium_diagnostics::Stage::SemanticAnalysis,
                adamantium_diagnostics::Severity::Warning,
                code,
                message,
                position.span,
            ),
        }
    }
}

/// Resolved storage slots referenced by a statement, shared with conservative analyses.
pub(crate) fn referenced_slots(statement: &Statement) -> HashSet<usize> {
    let mut reads = HashSet::new();
    visit_statement(
        statement,
        &mut HashSet::new(),
        &mut reads,
        &mut HashSet::new(),
    );
    reads
}

pub(crate) fn expression_slots(expression: &Expr) -> HashSet<usize> {
    let mut reads = HashSet::new();
    visit(expression, &mut reads, &mut HashSet::new());
    reads
}

#[cfg(test)]
pub fn warnings(program: &Program) -> Vec<String> {
    warning_reports(program)
        .into_iter()
        .map(|warning| {
            warning.position.error(format!(
                "warning[{}]: {}",
                warning.diagnostic.code, warning.diagnostic.message
            ))
        })
        .collect()
}

fn block_terminates(statements: &[Statement]) -> bool {
    statements.iter().any(statement_terminates)
}

fn statement_terminates(statement: &Statement) -> bool {
    match statement {
        Statement::Return | Statement::Exit(_) | Statement::Break | Statement::Continue => true,
        Statement::If(_, yes, no) => block_terminates(yes) && block_terminates(no),
        Statement::Match(_, arms, Some(fallback)) => {
            block_terminates(fallback) && arms.iter().all(|(_, body)| block_terminates(body))
        }
        _ => false,
    }
}

fn nested_unreachable(
    statements: &[Statement],
    position: crate::syntax::Position,
    warnings: &mut Vec<Warning>,
) {
    let mut terminated = false;
    for statement in statements {
        if terminated {
            warnings.push(Warning::new(
                position,
                "W001",
                "unreachable code after control transfer",
            ));
            break;
        }
        visit_unreachable_bodies(statement, position, warnings);
        terminated = statement_terminates(statement);
    }
}

fn visit_unreachable_bodies(
    statement: &Statement,
    position: crate::syntax::Position,
    warnings: &mut Vec<Warning>,
) {
    match statement {
        Statement::If(_, yes, no) => {
            nested_unreachable(yes, position, warnings);
            nested_unreachable(no, position, warnings);
        }
        Statement::While(_, body)
        | Statement::Until(_, body)
        | Statement::Loop(body)
        | Statement::For(_, _, _, body, _)
        | Statement::ForEach(_, _, body) => nested_unreachable(body, position, warnings),
        Statement::Match(_, arms, fallback) => {
            for (_, body) in arms {
                nested_unreachable(body, position, warnings);
            }
            if let Some(body) = fallback {
                nested_unreachable(body, position, warnings);
            }
        }
        _ => {}
    }
}

pub fn warning_reports(program: &Program) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let mut graph = HashMap::new();
    for function in &program.functions {
        let mut reads = HashSet::new();
        let mut declared = (0..function.parameters).collect::<HashSet<_>>();
        let mut calls = HashSet::new();
        for (check, _) in &function.postconditions {
            visit_statement(check, &mut declared, &mut reads, &mut calls);
        }
        let mut returned = false;
        let mut warned_unreachable = false;
        for (statement, position) in function.statements.iter().zip(&function.positions) {
            deprecated_alias_warnings(statement, &mut warnings);
            if returned {
                if !warned_unreachable {
                    warnings.push(Warning::new(
                        *position,
                        "W001",
                        "unreachable code after program termination",
                    ));
                    warned_unreachable = true;
                }
                continue;
            }
            visit_unreachable_bodies(statement, *position, &mut warnings);
            match statement {
                Statement::Noop(_) => (),
                Statement::Assign(slot, expr) => {
                    declared.insert(*slot);
                    visit(expr, &mut reads, &mut calls);
                }
                Statement::Disconnect(destination, source, _) => {
                    declared.insert(*destination);
                    reads.insert(*source);
                }
                Statement::Remove(slot) => {
                    reads.insert(*slot);
                }
                Statement::Clamp(slot, low, high) => {
                    reads.insert(*slot);
                    visit(low, &mut reads, &mut calls);
                    visit(high, &mut reads, &mut calls);
                }
                Statement::Print(expr, _) => visit(expr, &mut reads, &mut calls),
                Statement::Message(expr, _, _) => visit(expr, &mut reads, &mut calls),
                Statement::Assert(value, message, _) => {
                    visit(value, &mut reads, &mut calls);
                    if let Some(message) = message {
                        visit(message, &mut reads, &mut calls);
                    }
                }
                Statement::Call(call) => visit_call(call, &mut reads, &mut calls),
                Statement::SetField(object, _, value) => {
                    visit(object, &mut reads, &mut calls);
                    visit(value, &mut reads, &mut calls);
                }
                Statement::SetIndex(list, index, value, _) => {
                    visit(list, &mut reads, &mut calls);
                    visit(index, &mut reads, &mut calls);
                    visit(value, &mut reads, &mut calls);
                }
                Statement::MethodCall(expr) => visit(expr, &mut reads, &mut calls),
                Statement::If(condition, yes, no) => {
                    visit(condition, &mut reads, &mut calls);
                    for statement in yes.iter().chain(no) {
                        visit_statement(statement, &mut declared, &mut reads, &mut calls);
                    }
                }
                Statement::While(condition, body) | Statement::Until(condition, body) => {
                    visit(condition, &mut reads, &mut calls);
                    for statement in body {
                        visit_statement(statement, &mut declared, &mut reads, &mut calls);
                    }
                }
                Statement::Loop(body) => {
                    for statement in body {
                        visit_statement(statement, &mut declared, &mut reads, &mut calls);
                    }
                }
                Statement::For(slot, start, end, body, _) => {
                    declared.insert(*slot);
                    visit(start, &mut reads, &mut calls);
                    visit(end, &mut reads, &mut calls);
                    for statement in body {
                        visit_statement(statement, &mut declared, &mut reads, &mut calls);
                    }
                }
                Statement::ForEach(slot, collection, body) => {
                    declared.insert(*slot);
                    visit(collection, &mut reads, &mut calls);
                    for statement in body {
                        visit_statement(statement, &mut declared, &mut reads, &mut calls);
                    }
                }
                Statement::Match(value, arms, fallback) => {
                    visit(value, &mut reads, &mut calls);
                    for (pattern, body) in arms {
                        visit(&pattern.value, &mut reads, &mut calls);
                        for (_, test) in &pattern.payload_tests {
                            visit(test, &mut reads, &mut calls);
                        }
                        for (slot, _) in &pattern.bindings {
                            declared.insert(*slot);
                        }
                        declared.extend(pattern.nested_bindings.iter().copied());
                        for (_, nested) in &pattern.nested_patterns {
                            let mut nested_reads = HashSet::new();
                            visit(nested, &mut nested_reads, &mut calls);
                            nested_reads.retain(|slot| !pattern.nested_bindings.contains(slot));
                            reads.extend(nested_reads);
                        }
                        if let Some(guard) = &pattern.guard {
                            visit(guard, &mut reads, &mut calls);
                        }
                        for statement in body {
                            visit_statement(statement, &mut declared, &mut reads, &mut calls);
                        }
                    }
                    if let Some(body) = fallback {
                        for statement in body {
                            visit_statement(statement, &mut declared, &mut reads, &mut calls);
                        }
                    }
                }
                Statement::Break | Statement::Continue => (),
                Statement::Return | Statement::Exit(_) => (),
            }
            returned = statement_terminates(statement);
        }
        // A named result is read by both explicit and implicit return.
        if let Some(result) = function.result {
            reads.insert(result);
        }
        for (slot, (name, position)) in function.bindings.iter().enumerate() {
            if declared.contains(&slot)
                && !reads.contains(&slot)
                && !name.starts_with('_')
                && name != "self"
            {
                let kind = if slot < function.parameters {
                    "parameter"
                } else {
                    "variable"
                };
                warnings.push(Warning::new(
                    *position,
                    "W002",
                    format!("unused {kind} '{name}' in function '{}'", function.name),
                ));
            }
        }
        graph.insert(function.name.as_str(), calls);
    }
    // Follow calls from main: disconnected recursive groups are unused too.
    let mut reached = HashSet::new();
    let mut pending = vec!["main"];
    pending.extend(
        program
            .functions
            .iter()
            .filter(|function| function.owner.is_some())
            .map(|function| function.name.as_str()),
    );
    while let Some(name) = pending.pop() {
        if reached.insert(name)
            && let Some(calls) = graph.get(name)
        {
            pending.extend(calls.iter().map(String::as_str));
        }
    }
    for function in &program.functions {
        if function.owner.is_none()
            && !reached.contains(function.name.as_str())
            && !function.name.starts_with('_')
            && !function.name.starts_with("admod__std__io__")
            && !function.name.starts_with("admod__std__collections__")
        {
            warnings.push(Warning::new(
                function.position,
                "W003",
                format!(
                    "unused function '{}' (not reachable from main)",
                    function.name
                ),
            ));
        }
    }
    warnings
}

fn visit(expr: &Expr, reads: &mut HashSet<usize>, calls: &mut HashSet<String>) {
    match expr {
        Expr::Spanned(value, _) | Expr::Comptime(value) | Expr::NamedArgument(_, value) => {
            visit(value, reads, calls)
        }
        Expr::Variable(slot) => {
            reads.insert(*slot);
        }
        Expr::Call(call) => visit_call(call, reads, calls),
        Expr::Binary(_, a, b) | Expr::Compare(_, a, b) | Expr::Logical(_, a, b) => {
            visit(a, reads, calls);
            visit(b, reads, calls);
        }
        Expr::Negate(expr)
        | Expr::Positive(expr)
        | Expr::Not(expr)
        | Expr::Present(expr)
        | Expr::Annotated(expr, _)
        | Expr::Cast(expr, _, _) => visit(expr, reads, calls),
        Expr::Construct(_, fields) | Expr::EnumPayload(_, _, fields) => {
            for (_, value) in fields {
                visit(value, reads, calls);
            }
        }
        Expr::List(values) => {
            for value in values {
                visit(value, reads, calls);
            }
        }
        Expr::Index(list, index, _) => {
            visit(list, reads, calls);
            visit(index, reads, calls);
        }
        Expr::Field(object, _, _) => visit(object, reads, calls),
        Expr::MethodCall(object, _, arguments, _) => {
            visit(object, reads, calls);
            for argument in arguments {
                visit(argument, reads, calls);
            }
        }
        Expr::Try(statements) => {
            let mut declared = HashSet::new();
            for statement in statements {
                visit_statement(statement, &mut declared, reads, calls);
            }
        }
        Expr::Offset(slot) => {
            reads.insert(*slot);
        }
        Expr::Dereference(value, _) => visit(value, reads, calls),
        _ => (),
    }
}
fn visit_statement(
    statement: &Statement,
    declared: &mut HashSet<usize>,
    reads: &mut HashSet<usize>,
    calls: &mut HashSet<String>,
) {
    match statement {
        Statement::Noop(_) => (),
        Statement::Assign(slot, expr) => {
            declared.insert(*slot);
            visit(expr, reads, calls);
        }
        Statement::Disconnect(destination, source, _) => {
            declared.insert(*destination);
            reads.insert(*source);
        }
        Statement::Remove(slot) => {
            reads.insert(*slot);
        }
        Statement::Clamp(slot, low, high) => {
            reads.insert(*slot);
            visit(low, reads, calls);
            visit(high, reads, calls);
        }
        Statement::Print(expr, _)
        | Statement::MethodCall(expr)
        | Statement::Message(expr, _, _) => visit(expr, reads, calls),
        Statement::Assert(value, message, _) => {
            visit(value, reads, calls);
            if let Some(message) = message {
                visit(message, reads, calls);
            }
        }
        Statement::Call(call) => visit_call(call, reads, calls),
        Statement::SetField(object, _, value) => {
            visit(object, reads, calls);
            visit(value, reads, calls);
        }
        Statement::SetIndex(list, index, value, _) => {
            visit(list, reads, calls);
            visit(index, reads, calls);
            visit(value, reads, calls);
        }
        Statement::If(condition, yes, no) => {
            visit(condition, reads, calls);
            for s in yes.iter().chain(no) {
                visit_statement(s, declared, reads, calls);
            }
        }
        Statement::While(condition, body) | Statement::Until(condition, body) => {
            visit(condition, reads, calls);
            for s in body {
                visit_statement(s, declared, reads, calls);
            }
        }
        Statement::Loop(body) => {
            for s in body {
                visit_statement(s, declared, reads, calls);
            }
        }
        Statement::For(slot, start, end, body, _) => {
            declared.insert(*slot);
            visit(start, reads, calls);
            visit(end, reads, calls);
            for s in body {
                visit_statement(s, declared, reads, calls);
            }
        }
        Statement::ForEach(slot, collection, body) => {
            declared.insert(*slot);
            visit(collection, reads, calls);
            for statement in body {
                visit_statement(statement, declared, reads, calls);
            }
        }
        Statement::Match(value, arms, fallback) => {
            visit(value, reads, calls);
            for (pattern, body) in arms {
                visit(&pattern.value, reads, calls);
                for (_, test) in &pattern.payload_tests {
                    visit(test, reads, calls);
                }
                declared.extend(pattern.bindings.iter().map(|(slot, _)| *slot));
                declared.extend(pattern.nested_bindings.iter().copied());
                for (_, nested) in &pattern.nested_patterns {
                    let mut nested_reads = HashSet::new();
                    visit(nested, &mut nested_reads, calls);
                    nested_reads.retain(|slot| !pattern.nested_bindings.contains(slot));
                    reads.extend(nested_reads);
                }
                if let Some(guard) = &pattern.guard {
                    visit(guard, reads, calls);
                }
                for statement in body {
                    visit_statement(statement, declared, reads, calls);
                }
            }
            if let Some(body) = fallback {
                for statement in body {
                    visit_statement(statement, declared, reads, calls);
                }
            }
        }
        Statement::Exit(code) => {
            if let Some(code) = code {
                visit(code, reads, calls);
            }
        }
        Statement::Break | Statement::Continue | Statement::Return => (),
    }
}

fn deprecated_alias_warnings(statement: &Statement, warnings: &mut Vec<Warning>) {
    match statement {
        Statement::Disconnect(_, _, Some(position)) => {
            let mut warning = Warning::new(
                *position,
                "W004",
                "'disconect' is deprecated; use 'disconnect' instead",
            );
            warning
                .diagnostic
                .suggestions
                .push(adamantium_diagnostics::Suggestion {
                    message: "use the supported spelling `disconnect`".into(),
                    applicability: adamantium_diagnostics::Applicability::MachineApplicable,
                    edits: vec![adamantium_diagnostics::Edit {
                        span: position.span,
                        replacement: "disconnect".into(),
                    }],
                });
            warnings.push(warning);
        }
        Statement::If(_, yes, no) => {
            for statement in yes.iter().chain(no) {
                deprecated_alias_warnings(statement, warnings);
            }
        }
        Statement::While(_, body)
        | Statement::Until(_, body)
        | Statement::Loop(body)
        | Statement::For(_, _, _, body, _)
        | Statement::ForEach(_, _, body) => {
            for statement in body {
                deprecated_alias_warnings(statement, warnings);
            }
        }
        Statement::Match(_, arms, fallback) => {
            for (_, body) in arms {
                for statement in body {
                    deprecated_alias_warnings(statement, warnings);
                }
            }
            if let Some(body) = fallback {
                for statement in body {
                    deprecated_alias_warnings(statement, warnings);
                }
            }
        }
        _ => {}
    }
}
fn visit_call(call: &Call, reads: &mut HashSet<usize>, calls: &mut HashSet<String>) {
    calls.insert(call.name.clone());
    for argument in &call.arguments {
        visit(argument, reads, calls);
    }
}

/// Apply color after the CLI has chosen its terminal policy. Structured
/// diagnostics have already been rendered; source context stays uncolored.
pub fn colorize(rendered: &str) -> String {
    let mut indicator_color = 31;
    rendered
        .lines()
        .map(|line| {
            if line.starts_with("warning[") {
                indicator_color = 33;
            }
            if line.starts_with("error[") {
                indicator_color = 31;
            }
            let color = if line.starts_with("error[")
                || line.starts_with("error:")
                || line.starts_with("   - ")
            {
                Some(31)
            } else if line.starts_with("warning[") {
                Some(33)
            } else if line.starts_with("   + ") {
                Some(32)
            } else if line.trim_start().starts_with("= help:") {
                Some(36)
            } else {
                None
            };
            match color {
                Some(color) => format!("\x1b[{color}m{line}\x1b[0m"),
                None => {
                    if let Some((prefix, marker)) = line.split_once("| ")
                        && prefix.trim().is_empty()
                        && marker.trim_start().starts_with(['^', '-'])
                    {
                        format!("{prefix}| \x1b[{indicator_color}m{marker}\x1b[0m")
                    } else {
                        line.to_owned()
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_secondary_warning_markers_without_coloring_source() {
        let rendered = colorize("warning[W001]: test\n  1 | ^source\n   | --- secondary");
        assert!(
            rendered.contains("   | \x1b[33m--- secondary\x1b[0m"),
            "{rendered}"
        );
        assert!(rendered.contains("  1 | ^source\n"), "{rendered}");
    }

    #[test]
    fn renders_codes_context_highlights_and_suggestions() {
        let path = std::env::temp_dir().join("adamantium-render-diagnostic.ad");
        std::fs::write(&path, "fun main() {\nvar value=1\n}\n").unwrap();
        let rendered = render_errors(&format!(
            "{}:2:12: expected ';', found Symbol('}}')",
            path.display()
        ));
        assert!(rendered.contains("error[E100]"));
        assert!(rendered.contains("2 | var value=1"));
        assert!(rendered.contains('^'));
        assert!(rendered.contains("context: syntax analysis"));
        assert!(rendered.contains("help: add `;`"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn macos_private_temporary_paths_do_not_change_diagnostic_codes() {
        let control_flow = render_errors(
            "/private/var/folders/project/program.ad:1:14: 'break' can only be used inside a loop",
        );
        assert!(control_flow.starts_with("error[E000]"), "{control_flow}");
        assert!(!control_flow.contains("make the symbol public"));

        let syntax = render_errors(
            "/private/var/folders/project/program.ad:1:26: expected Symbol(';'), found Symbol('}')",
        );
        assert!(syntax.starts_with("error[E100]"), "{syntax}");
        assert!(syntax.contains("add `;`"), "{syntax}");
    }

    #[test]
    fn renders_structured_primary_secondary_note_and_help_fields() {
        let source = "var value = \"text\";\n";
        let diagnostic = adamantium_diagnostics::Diagnostic::at_stage(
            adamantium_diagnostics::Stage::TypeChecking,
            adamantium_diagnostics::Severity::Error,
            "E300",
            "mismatched types",
            adamantium_ir::Span { start: 12, end: 18 },
        )
        .with_primary_message("expected i32, found string")
        .with_secondary(adamantium_ir::Span { start: 4, end: 9 }, "declared here")
        .with_note("variable types are fixed")
        .with_help("convert the value before assigning it");
        let rendered = render_diagnostic(&diagnostic, Path::new("main.ad"), source);

        assert!(rendered.contains("error[E300]: mismatched types"));
        assert!(rendered.contains("^^^^^^ expected i32, found string"));
        assert!(rendered.contains("----- declared here"));
        assert!(rendered.contains("note: variable types are fixed"));
        assert!(rendered.contains("help: convert the value"));
        assert_eq!(render_errors(&rendered), rendered);
    }
    fn analyze(source: &str) -> Vec<String> {
        let program = crate::syntax::parse(source).unwrap();
        crate::typed::check(&program).unwrap();
        warnings(&program)
    }
    #[test]
    fn deprecated_spelling_has_a_machine_applicable_replacement() {
        let source = "fun main() { var source=1; var alias=source.as_variable; alias.disconect; print.newline(alias); }";
        let program = crate::syntax::parse(source).unwrap();
        let reports = warning_reports(&program);
        let warning = reports
            .iter()
            .find(|report| report.diagnostic.code == "W004")
            .unwrap();
        assert_eq!(warning.diagnostic.suggestions.len(), 1);
        let fixed = warning.diagnostic.suggestions[0].apply(source).unwrap();
        assert!(fixed.contains("alias.disconnect;"));
        assert!(
            analyze(&fixed)
                .iter()
                .all(|warning| !warning.contains("W004"))
        );
    }

    #[test]
    fn warns_when_the_legacy_disconect_spelling_is_used() {
        let result = analyze(
            "fun main() { var source=1; var alias=source.as_variable; alias.disconect; print.newline(alias); }",
        );
        assert!(
            result.iter().any(|warning| {
                warning.contains("warning[W004]") && warning.contains("use 'disconnect' instead")
            }),
            "{result:?}"
        );
        assert!(
            analyze("fun main() { var source=1; var alias=source.as_variable; alias.disconnect; print.newline(alias); }")
                .iter()
                .all(|warning| !warning.contains("W004"))
        );
    }
    #[test]
    fn ignores_dead_reads_and_calls() {
        let result = analyze(
            "fun main() { entry(); }\nfun entry() r:int {\nvar unused = 10;\nr = 0;\nreturn r;\nprint.newline(unused);\ndead();\n}\nfun dead() r:int { r = 1; }",
        );
        assert!(result.iter().any(|s| s.starts_with("6:1: warning[W001]")));
        assert!(
            result
                .iter()
                .any(|s| s.contains("unused variable 'unused'"))
        );
        assert!(result.iter().any(|s| s.contains("unused function 'dead'")));
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn terminating_branches_make_following_statements_unreachable() {
        let result = analyze(
            "fun f(x:bool) result:None { if x { return result; } else { return result; } print.newline(1); } fun main() { f(true); }",
        );
        assert!(result.iter().any(|w| w.contains("W001")), "{result:?}");
    }

    #[test]
    fn loop_control_makes_following_body_statements_unreachable() {
        for control in ["break", "continue"] {
            let source = format!(
                "fun main() {{ loop {{ {control}; print.newline(1); }} print.newline(2); }}"
            );
            let result = analyze(&source);
            assert_eq!(
                result.iter().filter(|w| w.contains("W001")).count(),
                1,
                "{result:?}"
            );
        }
    }

    #[test]
    fn exit_makes_following_code_unreachable() {
        let result = analyze("fun main() { exit(); print.newline(1); }");
        assert!(
            result
                .iter()
                .any(|warning| warning.contains("warning[W001]"))
        );
    }
    #[test]
    fn follows_calls_and_reports_disconnected_cycles() {
        let result = analyze(
            "fun main() { print.newline(a()); } fun a() r:int { r = b(); } fun b() r:int { r = 1; } fun x() r:int { r = y(); } fun y() r:int { r = x(); }",
        );
        assert_eq!(result.len(), 2);
        assert!(result[0].contains("unused function 'x'"));
        assert!(result[1].contains("unused function 'y'"));
    }
    #[test]
    fn distinguishes_reads_writes_parameters_and_intentional_unused_names() {
        let result = analyze(
            "fun main() { var written = 1; written = 2; var _ignored = 1; print.newline(f(1,2)); } fun f(used:int,unused:int) r:int { var value = used; value =+ 1; value.clamp(0,10); r = value; } fun _reserved() r:None {}",
        );
        assert_eq!(result.len(), 2);
        assert!(result[0].contains("unused variable 'written'"));
        assert!(result[1].contains("unused parameter 'unused'"));
    }
    #[test]
    fn result_variables_and_arguments_are_used() {
        assert!(analyze("fun main() { var a = 1; var result = add(a,2); print.newline(result); } fun add(a:int,b:int) r:int { r = a+b; return r; }").is_empty());
    }
}
