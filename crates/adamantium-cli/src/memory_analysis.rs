//! Conservative allocation-retention analysis of resolved, type-checked source.
//! No ownership is inferred: slots are parser-resolved storage identities. Only
//! nonempty scalar List literals are tracked. Any possible escape excludes the
//! entire slot; unknown calls and aggregate operations are deliberately opaque.
use crate::{
    build_config::Config,
    diagnostics,
    syntax::{self, Expr, Statement},
};
use adamantium_diagnostics::{Diagnostic, Severity};
use std::collections::{HashMap, HashSet};

type State = HashMap<usize, Vec<syntax::Position>>;

pub fn analyze(program: &syntax::Program, config: &Config) -> Vec<(syntax::Position, Diagnostic)> {
    if config.text("on-memory-leak") == "pass"
        || matches!(config.text("garbage-collector"), "normal" | "ownership")
    {
        return Vec::new();
    }
    let severity = if config.text("on-memory-leak") == "abort" {
        Severity::Error
    } else {
        Severity::Warning
    };
    analyze_memory(program, severity)
}

fn analyze_memory(
    program: &syntax::Program,
    severity: Severity,
) -> Vec<(syntax::Position, Diagnostic)> {
    let mut reports = Vec::new();
    for function in &program.functions {
        if function.async_kind != syntax::AsyncKind::Ordinary {
            continue;
        }
        let mut excluded = HashSet::new();
        excluded.extend(function.result);
        escapes(&function.statements, &mut excluded);
        let mut pass = Pass {
            excluded,
            severity,
            reports: &mut reports,
            seen: HashSet::new(),
            continued: false,
            broken: false,
        };
        let mut state = State::new();
        pass.block(&function.statements, &mut state);
        // The native entry wrapper immediately calls ad_exit after main.
        // Values retained until that boundary have no abandoned lifetime.
        if function.name != "main" {
            pass.finish(
                &state,
                None,
                "the function may finish without retaining this List",
            );
        }
    }
    reports.sort_by_key(|(position, _)| (position.module(), position.span.start));
    reports
}

fn expression_position(expr: &Expr) -> Option<syntax::Position> {
    match expr {
        Expr::Spanned(_, position) => Some(*position),
        Expr::Annotated(value, _) => expression_position(value),
        _ => None,
    }
}

fn literal(expr: &Expr) -> Option<syntax::Position> {
    match expr {
        Expr::Spanned(value, position) => {
            if let Expr::List(values) = value.unspanned()
                && !values.is_empty()
                && values.iter().all(|v| {
                    matches!(
                        v.unspanned(),
                        Expr::Integer(_)
                            | Expr::Decimal(_)
                            | Expr::Bool(_)
                            | Expr::EnumVariant(_, _)
                    )
                })
            {
                return Some(*position);
            }
            literal(value)
        }
        Expr::Annotated(value, _) => literal(value),
        _ => None,
    }
}

// A function-wide escape exclusion trades coverage for avoiding false positives
// when containers, aliases, offsets or calls may retain a value. Reuse the
// existing exhaustive AST visitor rather than matching source/function names.
fn escapes(body: &[Statement], excluded: &mut HashSet<usize>) {
    for statement in body {
        match statement {
            Statement::Assign(_, value) if literal(value).is_some() => (),
            Statement::Print(value, _) if matches!(value.unspanned(), Expr::Variable(_)) => (),
            Statement::Remove(_)
            | Statement::Return
            | Statement::Break
            | Statement::Continue
            | Statement::Noop(_) => (),
            Statement::If(condition, yes, no) => {
                excluded.extend(diagnostics::expression_slots(condition));
                escapes(yes, excluded);
                escapes(no, excluded);
            }
            Statement::While(condition, body)
            | Statement::Until(condition, body)
            | Statement::ForEach(_, condition, body) => {
                excluded.extend(diagnostics::expression_slots(condition));
                escapes(body, excluded);
            }
            Statement::For(_, start, end, body, _) => {
                excluded.extend(diagnostics::expression_slots(start));
                excluded.extend(diagnostics::expression_slots(end));
                escapes(body, excluded);
            }
            Statement::Loop(body) => escapes(body, excluded),
            Statement::Match(value, branches, fallback) => {
                excluded.extend(diagnostics::expression_slots(value));
                for (pattern, body) in branches {
                    excluded.extend(diagnostics::expression_slots(&pattern.value));
                    for (_, test) in &pattern.payload_tests {
                        excluded.extend(diagnostics::expression_slots(test));
                    }
                    for (_, nested) in &pattern.nested_patterns {
                        excluded.extend(diagnostics::expression_slots(nested));
                    }
                    if let Some(guard) = &pattern.guard {
                        excluded.extend(diagnostics::expression_slots(guard));
                    }
                    escapes(body, excluded);
                }
                if let Some(body) = fallback {
                    escapes(body, excluded);
                }
            }
            _ => excluded.extend(diagnostics::referenced_slots(statement)),
        }
    }
}

struct Pass<'a> {
    excluded: HashSet<usize>,
    severity: Severity,
    reports: &'a mut Vec<(syntax::Position, Diagnostic)>,
    seen: HashSet<(usize, u32)>,
    continued: bool,
    broken: bool,
}
impl Pass<'_> {
    fn report(
        &mut self,
        allocation: syntax::Position,
        loss: Option<syntax::Position>,
        reason: &str,
    ) {
        if !self
            .seen
            .insert((allocation.module(), allocation.span.start))
        {
            return;
        }
        let mut diagnostic = Diagnostic::error("E0401", "potential memory leak detected", loss.unwrap_or(allocation).span)
            .with_primary_message(reason)
            .with_note("Runtime collection is disabled for this build. Abandoned List storage remains registered until process exit; remove does not deallocate it.");
        diagnostic.severity = self.severity;
        if loss.is_some() {
            diagnostic = diagnostic.with_secondary(allocation.span, "List storage allocated here");
        }
        self.reports.push((allocation, diagnostic));
    }
    fn finish(&mut self, state: &State, loss: Option<syntax::Position>, reason: &str) {
        for allocations in state.values() {
            for allocation in allocations {
                self.report(*allocation, loss, reason);
            }
        }
    }
    fn block(&mut self, body: &[Statement], state: &mut State) -> bool {
        for statement in body {
            match statement {
                Statement::Assign(slot, value) => {
                    if let Some(old) = state.remove(slot) {
                        for allocation in old {
                            self.report(
                                allocation,
                                expression_position(value),
                                "this assignment may abandon the previous List storage",
                            );
                        }
                    }
                    if !self.excluded.contains(slot)
                        && let Some(position) = literal(value)
                    {
                        state.insert(*slot, vec![position]);
                    }
                }
                // The parser emits Remove only for the final reachable name;
                // removals with live aliases are Noop instead. It does not free.
                Statement::Remove(slot) => {
                    if let Some(allocations) = state.remove(slot) {
                        for allocation in allocations {
                            self.report(
                                allocation,
                                None,
                                "removing the final name may abandon this List storage",
                            );
                        }
                    }
                }
                Statement::If(condition, yes, no) => {
                    if let Expr::Bool(value) = condition.unspanned() {
                        if !self.block(if *value { yes } else { no }, state) {
                            return false;
                        }
                        continue;
                    }
                    let mut other = state.clone();
                    let yes_continues = self.block(yes, state);
                    let no_continues = self.block(no, &mut other);
                    merge(state, other);
                    if !yes_continues && !no_continues {
                        return false;
                    }
                }
                Statement::Match(_, branches, fallback) => {
                    let before = state.clone();
                    state.clear();
                    let mut continues = fallback.is_none();
                    if fallback.is_none() {
                        merge(state, before.clone());
                    }
                    for (_, body) in branches {
                        let mut branch = before.clone();
                        continues |= self.block(body, &mut branch);
                        merge(state, branch);
                    }
                    if let Some(body) = fallback {
                        let mut branch = before;
                        continues |= self.block(body, &mut branch);
                        merge(state, branch);
                    }
                    if !continues {
                        return false;
                    }
                }
                Statement::While(_, body)
                | Statement::Until(_, body)
                | Statement::Loop(body)
                | Statement::For(_, _, _, body, _)
                | Statement::ForEach(_, _, body) => {
                    let iterations = iterations(statement);
                    if matches!(iterations, Iterations::Empty) {
                        continue;
                    }
                    let before = state.clone();
                    let outer_continue = self.continued;
                    let outer_break = self.broken;
                    self.continued = false;
                    self.broken = false;
                    let falls_through = self.block(body, state);
                    if (falls_through || self.continued)
                        && matches!(
                            iterations,
                            Iterations::Repeated | Iterations::Unbounded | Iterations::Unknown
                        )
                    {
                        // A surviving allocation introduced by this body can
                        // be replaced at the same site on a later iteration.
                        // Inspect state rather than revisiting nested ASTs.
                        for (slot, allocations) in state.iter() {
                            for allocation in allocations {
                                if !before.get(slot).is_some_and(|old| {
                                    old.iter().any(|p| {
                                        p.span == allocation.span
                                            && p.module() == allocation.module()
                                    })
                                }) {
                                    self.report(
                                        *allocation,
                                        None,
                                        "a later loop iteration may abandon this List storage",
                                    );
                                }
                            }
                        }
                    }
                    let can_break = self.broken;
                    self.continued = outer_continue;
                    self.broken = outer_break;
                    if matches!(iterations, Iterations::Unknown) {
                        merge(state, before);
                    }
                    if !can_break && matches!(iterations, Iterations::Unbounded) {
                        // No path can reach the following source statements.
                        state.clear();
                        return false;
                    }
                }
                Statement::Return => {
                    self.finish(state, None, "an early return may abandon this List storage");
                    state.clear();
                    return false;
                }
                // exit shuts down the runtime; process-lifetime retention ends.
                Statement::Exit(_) => {
                    state.clear();
                    return false;
                }
                Statement::Continue => {
                    self.continued = true;
                    return false;
                }
                Statement::Break => {
                    self.broken = true;
                    return false;
                }
                _ => (),
            }
        }
        true
    }
}
enum Iterations {
    Empty,
    Once,
    Repeated,
    Unbounded,
    Unknown,
}

fn iterations(statement: &Statement) -> Iterations {
    use Iterations::*;
    match statement {
        Statement::Loop(_) => Unbounded,
        Statement::While(condition, _) | Statement::Until(condition, _) => {
            match condition.unspanned() {
                Expr::Bool(value) if *value == matches!(statement, Statement::While(..)) => {
                    Unbounded
                }
                Expr::Bool(_) => Empty,
                _ => Unknown,
            }
        }
        Statement::For(_, start, end, _, endpoint) => match (start.unspanned(), end.unspanned()) {
            (Expr::Integer(start), Expr::Integer(end)) => {
                match end.saturating_sub(*start).saturating_add(i128::from(
                    *endpoint == adamantium_ir::typed::RangeEnd::Inclusive,
                )) {
                    count if count <= 0 => Empty,
                    1 => Once,
                    _ => Repeated,
                }
            }
            _ => Unknown,
        },
        Statement::ForEach(_, value, _) => match value.unspanned() {
            Expr::List(values) => match values.len() {
                0 => Empty,
                1 => Once,
                _ => Repeated,
            },
            _ => Unknown,
        },
        _ => unreachable!("iteration analysis requires a loop"),
    }
}

fn merge(state: &mut State, other: State) {
    for (slot, allocations) in other {
        let target = state.entry(slot).or_default();
        for allocation in allocations {
            if !target
                .iter()
                .any(|p| p.span == allocation.span && p.module() == allocation.module())
            {
                target.push(allocation);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reports(source: &str) -> Vec<(syntax::Position, Diagnostic)> {
        let parsed =
            syntax::parse_modules_with_mode(&[(String::new(), source.into())], false).unwrap();
        crate::typed::check(&parsed).unwrap();
        analyze_memory(&parsed, Severity::Error)
    }

    #[test]
    fn loop_cardinality_distinguishes_dead_single_and_repeated_allocations() {
        for (loop_source, expected) in [
            ("while false", false),
            ("until true", false),
            ("for i in 2..1", false),
            ("for i in 0..1", false),
            ("for i in 0..2", true),
            ("for i in List[1]", false),
            ("for i in List[1,2]", true),
            ("while true", true),
            ("until false", true),
        ] {
            let source = format!("fun main() {{ {loop_source} {{ var items=List[1]; }} }}");
            assert_eq!(!reports(&source).is_empty(), expected, "{source}");
        }
        // Symbolic bounds may skip or repeat, so an allocation must survive
        // the join and be diagnosed when the last name is removed.
        assert!(!reports("fun work(n:int) r:None { var items=List[1]; for i in 0..n {} items.remove; } fun main() { work(0); }").is_empty());
    }

    #[test]
    fn direct_allocation_and_overwrite_have_original_byte_spans() {
        let source = "fun main() { var items=List[1,2]; items=List[3]; }";
        let reports = reports(source);
        assert_eq!(reports.len(), 1);
        let overwritten = &reports[0].1;
        assert_eq!(
            &source[overwritten.secondary[0].span.start as usize
                ..overwritten.secondary[0].span.end as usize],
            "List[1,2]"
        );
        assert!(overwritten.suggestions.is_empty());
        assert!(overwritten.help.is_none());
        assert!(overwritten.message.contains("potential"));
    }

    #[test]
    fn branches_early_returns_and_loops_are_visited() {
        for source in [
            "fun work(flag:bool) r:None { var items=List[1]; if flag { return r; } } fun main() { work(true); }",
            "fun work(flag:bool) r:None { if flag { var items=List[1]; } } fun main() { work(true); }",
            "fun main() { for i in 0..3 { var items=List[1]; } }",
            "fun main() { for i in 0..3 { var items=List[1]; continue; } }",
            "fun work(flag:bool) r:None { var items=List[1]; if flag { items.remove; } } fun main() { work(true); }",
            "fun work() r:None { loop { var items=List[1]; break; } } fun main() { work(); }",
            "fun main() { var items=List[1]; items.remove; }",
        ] {
            assert!(!reports(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn scalar_static_empty_dead_and_transferred_values_are_excluded() {
        for source in [
            "fun main() { var items=List[1]; print.newline(items); }",
            "fun work() r:None { var items=List[1]; loop { print.newline(items); } } fun main() { work(); }",
            "fun work() r:None { var items=List[1]; while true { exit(); } } fun main() { work(); }",
            "fun main() { for i in 0..1 { var items=List[1]; } }",
            "fun main() { for i in 0..0 { var items=List[1]; items.remove; } }",
            "fun main() { var x=1; x=2; print.newline(x); }",
            "fun main() { var x=\"literal\"; print.newline(x); }",
            "fun main() { var x=List[]:List[int]; }",
            "fun main() { if false { var x=List[1]; } while false { var y=List[2]; } }",
            "fun make() r:List[int] { r=List[1]; return r; } fun main() { print.newline(make()); }",
            "fun consume(x:List[int]) r:None {} fun main() { var x=List[1]; consume(x); }",
            "fun main() { var x=List[1]; var a=x.as_variable; var y=x; print.newline(y); }",
        ] {
            assert!(reports(source).is_empty(), "{source}");
        }
    }
}
