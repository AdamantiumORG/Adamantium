//! Automatic copy elision over resolved storage identities. This reuses the
//! typed transfers and root releases; allocation ownership stays with the runtime.
mod lifetimes;
pub mod scopes;
use super::{Expression, Function, Instruction, Kind, Type, visit};
use std::collections::HashSet;
use visit::{Visitor, visit_block};

/// Explicit reference signatures must be checked in compatibility modes too:
/// their raw slot ABI cannot return a callee's stack address in any mode.
pub(super) fn validate_reference_calls(program: &super::Program) -> Result<(), String> {
    if program.classes.iter().any(|class| {
        class
            .fields
            .iter()
            .any(|field| scopes::contains_offset(field.ty))
    }) || program.functions.iter().any(|function| {
        function
            .types
            .iter()
            .any(|&ty| !matches!(ty, Type::Offset(_)) && scopes::contains_offset(ty))
    }) {
        return Err(
            "reference storage in containers or class fields requires a verified heap lifetime"
                .into(),
        );
    }
    if program.functions.iter().any(|function| {
        function.types[..function.parameters]
            .iter()
            .any(|ty| matches!(ty, Type::Offset(_)))
            || function
                .result
                .is_some_and(|slot| matches!(function.types[slot], Type::Offset(_)))
    }) {
        // Exceptional provenance needs a separate transfer function; do not
        // infer a contract from a CFG that omits an expression's try body.
        struct Exceptional(bool);
        impl Visitor for Exceptional {
            fn expression(&mut self, e: &Expression) {
                self.0 |= matches!(e.kind, Kind::Try(_));
            }
        }
        for function in &program.functions {
            if function
                .types
                .iter()
                .any(|ty| matches!(ty, Type::Offset(_)))
            {
                let mut exceptional = Exceptional(false);
                visit_block(&function.instructions, &mut exceptional);
                if exceptional.0 {
                    return Err("reference call contracts across exceptional control flow are not supported yet".into());
                }
            }
        }
        lifetimes::validate(&program.functions)?;
    }
    Ok(())
}

#[derive(Default)]
struct Uses {
    slots: HashSet<usize>,
    pinned: HashSet<usize>,
    exceptional: bool,
}
impl Visitor for Uses {
    fn statement(&mut self, statement: &Instruction) {
        match statement {
            Instruction::Disconnect(dst, src) => {
                self.slots.insert(*src);
                self.pinned.extend([*dst, *src]);
            }
            Instruction::Move(_, src) => {
                self.slots.insert(*src);
            }
            Instruction::Clamp(slot, ..) => {
                self.slots.insert(*slot);
            }
            _ => {}
        }
    }
    fn expression(&mut self, expression: &Expression) {
        match expression.kind {
            Kind::Variable(slot) => {
                self.slots.insert(slot);
            }
            Kind::Address(slot) => {
                self.slots.insert(slot);
                self.pinned.insert(slot);
            }
            Kind::Try(_) => self.exceptional = true,
            // Optional wrapping shares aggregate storage. Methods and opaque
            // collection operations may retain their receiver/arguments.
            Kind::Convert(_) if matches!(expression.ty, Type::Optional(_)) => {
                self.pinned.extend(expression_slots(expression));
            }
            Kind::MethodCall(..) | Kind::Collection(..) => {
                self.pinned.extend(expression_slots(expression));
            }
            _ => {}
        }
    }
}

fn expression_slots(expression: &Expression) -> HashSet<usize> {
    struct Slots(HashSet<usize>);
    impl Visitor for Slots {
        fn expression(&mut self, e: &Expression) {
            if let Kind::Variable(slot) | Kind::Address(slot) = e.kind {
                self.0.insert(slot);
            }
        }
    }
    let mut slots = Slots(HashSet::new());
    visit::visit_expression(expression, &mut slots);
    slots.0
}

/// Slots whose complete List tree has independent array storage and no
/// escaping aliases. Strings, optionals, classes and opaque values are excluded.
pub fn independent_list(ty: Type) -> bool {
    fn tree(ty: Type) -> bool {
        match ty {
            Type::List(inner) => Type::from_id(inner).is_some_and(tree),
            Type::Char | Type::Bool | Type::None => true,
            ty => ty.numeric(),
        }
    }
    matches!(ty, Type::List(_)) && tree(ty)
}

/// Native for-each lowering keeps its collection pointer throughout the loop.
/// These roots cannot participate in eager replacement without a loan proof.
pub fn iterator_roots(function: &Function) -> HashSet<usize> {
    struct Iterators(HashSet<usize>);
    impl Visitor for Iterators {
        fn statement(&mut self, s: &Instruction) {
            if let Instruction::ForEach(_, collection, _) = s {
                self.0.extend(expression_slots(collection));
            }
        }
    }
    let mut iterators = Iterators(HashSet::new());
    visit_block(&function.instructions, &mut iterators);
    iterators.0
}

/// Index lowering retains the base pointer while evaluating the index and
/// replacement. A nested try can write that same root before dereferencing it.
/// Keep its old storage in the region rather than eagerly reclaiming it.
fn replacement_conflicts(function: &Function) -> HashSet<usize> {
    #[derive(Default)]
    struct Writes(HashSet<usize>);
    impl Visitor for Writes {
        fn statement(&mut self, s: &Instruction) {
            match s {
                Instruction::Assign(slot, _) | Instruction::Release(slot) => {
                    self.0.insert(*slot);
                }
                Instruction::Move(dst, src) | Instruction::Disconnect(dst, src) => {
                    self.0.extend([*dst, *src]);
                }
                Instruction::SetField(object, ..) | Instruction::SetIndex(object, ..) => {
                    self.0.extend(expression_slots(object));
                }
                _ => {}
            }
        }
    }
    struct Conflicts(HashSet<usize>);
    impl Conflicts {
        fn check(&mut self, base: &Expression, expressions: &[&Expression]) {
            let mut writes = Writes::default();
            for expression in expressions {
                visit::visit_expression(expression, &mut writes);
            }
            self.0
                .extend(expression_slots(base).intersection(&writes.0));
        }
    }
    impl Visitor for Conflicts {
        fn expression(&mut self, e: &Expression) {
            if let Kind::Index(base, index, _) = &e.kind {
                self.check(base, &[index]);
            }
        }
        fn statement(&mut self, s: &Instruction) {
            if let Instruction::SetIndex(base, index, value, _) = s {
                self.check(base, &[index, value]);
            }
        }
    }
    let mut conflicts = Conflicts(HashSet::new());
    visit_block(&function.instructions, &mut conflicts);
    conflicts.0
}

pub fn replaceable_lists(function: &Function) -> HashSet<usize> {
    let mut uses = Uses::default();
    visit_block(&function.instructions, &mut uses);
    struct Iterators(HashSet<usize>);
    impl Visitor for Iterators {
        fn statement(&mut self, s: &Instruction) {
            if let Instruction::ForEach(slot, ..) = s {
                self.0.insert(*slot);
            }
        }
    }
    let mut roots = iterator_roots(function);
    roots.extend(replacement_conflicts(function));
    let mut iterators = Iterators(roots);
    visit_block(&function.instructions, &mut iterators);
    struct Mutates(bool);
    impl Visitor for Mutates {
        fn statement(&mut self, statement: &Instruction) {
            self.0 |= matches!(statement, Instruction::SetIndex(..));
        }
    }
    let mut mutates = Mutates(false);
    visit_block(&function.instructions, &mut mutates);
    // SetIndex excludes read-only call borrowing. These parameter arrays are
    // therefore deep copies or proven exclusive loans at every native call.
    let first = if mutates.0 { 0 } else { function.parameters };
    (first..function.types.len())
        .filter(|slot| {
            independent_list(function.types[*slot])
                && !uses.pinned.contains(slot)
                && !iterators.0.contains(slot)
        })
        .collect()
}

/// A deep-copied scalar List tree can replace its element arrays independently.
/// Iterator and expression loans are already excluded from the supplied plans.
pub fn independent_element_base(
    base: &Expression,
    lists: &HashSet<usize>,
    fields: &HashSet<usize>,
) -> bool {
    independent_list(base.ty)
        && match &base.kind {
            Kind::Variable(slot) => lists.contains(slot),
            Kind::Index(parent, _, _) => independent_element_base(parent, lists, fields),
            Kind::Field(object, _) => {
                matches!(object.kind, Kind::Variable(slot) if fields.contains(&slot))
            }
            _ => false,
        }
}

/// Class roots captured by optional references or alias disconnection cannot
/// be explicitly destroyed while those references may remain. Their binding
/// removal leaves destruction to the allocation owner instead.
pub fn borrowed_class_roots(function: &Function) -> HashSet<usize> {
    struct Captures(HashSet<usize>);
    impl Visitor for Captures {
        fn statement(&mut self, s: &Instruction) {
            if let Instruction::Disconnect(dst, src) = s {
                self.0.extend([*dst, *src]);
            }
        }
        fn expression(&mut self, e: &Expression) {
            if matches!(e.ty, Type::Optional(_)) && matches!(e.kind, Kind::Convert(_)) {
                self.0.extend(expression_slots(e));
            }
        }
    }
    let mut captures = Captures(HashSet::new());
    visit_block(&function.instructions, &mut captures);
    captures
        .0
        .retain(|&slot| matches!(function.types[slot], Type::Class(_)));
    captures.0
}

/// Fresh local class roots that cannot share their field arrays with another
/// class value. Direct field reads are allowed; copying/capturing/passing the
/// object, offset targets and alias disconnections exclude the optimization.
pub fn independent_field_owners(function: &Function) -> HashSet<usize> {
    struct Owners<'a> {
        types: &'a [Type],
        candidates: HashSet<usize>,
        excluded: HashSet<usize>,
        receivers: HashSet<usize>,
    }
    impl Visitor for Owners<'_> {
        fn statement(&mut self, s: &Instruction) {
            match s {
                Instruction::Assign(slot, value) if matches!(self.types[*slot], Type::Class(_)) => {
                    if matches!(value.kind, Kind::Construct(..)) {
                        self.candidates.insert(*slot);
                    } else {
                        self.excluded.insert(*slot);
                    }
                }
                Instruction::Move(dst, _) => {
                    self.excluded.insert(*dst);
                }
                Instruction::SetField(object, ..) => {
                    self.receivers.insert(object as *const Expression as usize);
                }
                _ => {}
            }
        }
        fn expression(&mut self, e: &Expression) {
            if let Kind::Field(object, _) = &e.kind {
                self.receivers
                    .insert(object.as_ref() as *const Expression as usize);
            }
            if let Kind::Variable(slot) = e.kind
                && matches!(e.ty, Type::Class(_))
                && !self.receivers.contains(&(e as *const Expression as usize))
            {
                self.excluded.insert(slot);
            }
        }
    }
    let mut uses = Uses::default();
    visit_block(&function.instructions, &mut uses);
    let mut excluded = uses.pinned;
    excluded.extend(iterator_roots(function));
    excluded.extend(replacement_conflicts(function));
    let mut owners = Owners {
        types: &function.types,
        candidates: HashSet::new(),
        excluded,
        receivers: HashSet::new(),
    };
    visit_block(&function.instructions, &mut owners);
    owners
        .candidates
        .retain(|slot| *slot >= function.parameters && !owners.excluded.contains(slot));
    owners.candidates
}

// Transfers preserve each type's existing copy behavior: no layout traversal
// is needed when the old outer value cannot be observed again.
fn copy_storage(ty: Type) -> bool {
    matches!(ty, Type::Class(_) | Type::Enum(_) | Type::List(_))
}

struct Node {
    statement: Option<*const Instruction>,
    uses: HashSet<usize>,
    definition: Option<usize>,
    successors: Vec<usize>,
}

fn visit_inputs(statement: &Instruction, visitor: &mut impl Visitor) {
    match statement {
        Instruction::If(e, ..)
        | Instruction::While(e, _)
        | Instruction::Until(e, _)
        | Instruction::ForEach(_, e, _) => visit::visit_expression(e, visitor),
        Instruction::For(_, start, end, _, _) => {
            visit::visit_expression(start, visitor);
            visit::visit_expression(end, visitor);
        }
        Instruction::Loop(_) => {}
        Instruction::Match(e, arms, _) => {
            visit::visit_expression(e, visitor);
            for (pattern, _) in arms {
                visit::visit_expression(pattern, visitor);
            }
        }
        _ => visit_block(std::slice::from_ref(statement), visitor),
    }
}

fn graph(
    body: &[Instruction],
    next: usize,
    loop_edges: Option<(usize, usize)>,
    nodes: &mut Vec<Node>,
    result: Option<usize>,
) -> usize {
    let mut next = next;
    for statement in body.iter().rev() {
        let id = nodes.len();
        let mut uses = Uses::default();
        visit_inputs(statement, &mut uses);
        nodes.push(Node {
            statement: Some(statement),
            uses: uses.slots,
            definition: match statement {
                Instruction::Assign(slot, _)
                | Instruction::Disconnect(slot, _)
                | Instruction::Move(slot, _)
                | Instruction::Release(slot) => Some(*slot),
                _ => None,
            },
            successors: vec![next],
        });
        let edges = match statement {
            Instruction::Return => {
                nodes[id].uses.extend(result);
                vec![]
            }
            Instruction::Exit(_) => vec![],
            Instruction::Break => vec![loop_edges.map_or(next, |edges| edges.1)],
            Instruction::Continue => vec![loop_edges.map_or(next, |edges| edges.0)],
            Instruction::If(_, yes, no) => vec![
                graph(yes, next, loop_edges, nodes, result),
                graph(no, next, loop_edges, nodes, result),
            ],
            Instruction::Match(_, arms, fallback) => {
                let mut edges = arms
                    .iter()
                    .map(|(_, body)| graph(body, next, loop_edges, nodes, result))
                    .collect::<Vec<_>>();
                edges.push(
                    fallback
                        .as_ref()
                        .map_or(next, |body| graph(body, next, loop_edges, nodes, result)),
                );
                edges
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => {
                vec![next, graph(body, id, Some((id, next)), nodes, result)]
            }
            Instruction::Loop(body) => {
                vec![graph(body, id, Some((id, next)), nodes, result)]
            }
            _ => vec![next],
        };
        nodes[id].successors = edges;
        next = id;
    }
    next
}

/// Elide an aggregate copy only when every successor path is finished with its source.
/// Address-taken slots and alias disconnects are pinned for the whole function.
// shortcut: caught-error bodies retain copies, extend when exceptional CFG edges are modeled.
pub(super) fn infer_moves(function: &mut Function) {
    let mut uses = Uses::default();
    visit_block(&function.instructions, &mut uses);
    if uses.exceptional {
        return;
    }
    uses.pinned.extend(0..function.parameters);
    let (nodes, live) = liveness(function);
    let mut transfers = std::collections::HashMap::new();
    for node in &nodes {
        let Some(statement) = node.statement else {
            continue;
        };
        // Statement pointers are identity keys only, never dereferenced. The IR
        // vectors stay in place until the following in-place rewrite finishes.
        transfers.insert(
            statement,
            node.successors
                .iter()
                .flat_map(|&id| live[id].iter().copied())
                .collect::<HashSet<_>>(),
        );
    }
    rewrite(&mut function.instructions, &uses.pinned, &transfers);
}

fn liveness(function: &Function) -> (Vec<Node>, Vec<HashSet<usize>>) {
    let mut nodes = vec![Node {
        statement: None,
        uses: function.result.into_iter().collect(),
        definition: None,
        successors: vec![],
    }];
    graph(&function.instructions, 0, None, &mut nodes, function.result);
    let mut live = vec![HashSet::<usize>::new(); nodes.len()];
    loop {
        let mut changed = false;
        for (id, node) in nodes.iter().enumerate() {
            let mut input = node
                .successors
                .iter()
                .flat_map(|&id| live[id].iter().copied())
                .collect::<HashSet<_>>();
            if let Some(slot) = node.definition {
                input.remove(&slot);
            }
            input.extend(&node.uses);
            if input != live[id] {
                live[id] = input;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (nodes, live)
}

/// Clear local roots at their proven last use. The existing collector retains
/// shared nested fields; worker frames drop their existing owned values.
pub(super) fn infer_releases(function: &mut Function) {
    let mut uses = Uses::default();
    visit_block(&function.instructions, &mut uses);
    // shortcut: skip caught-error functions, extend when exceptional edges are modeled.
    if uses.exceptional {
        return;
    }
    uses.pinned.extend(0..function.parameters);
    uses.pinned.extend(function.result);
    let (nodes, live) = liveness(function);
    let mut releases = std::collections::HashMap::new();
    for node in &nodes {
        let Some(statement) = node.statement else {
            continue;
        };
        let after = node
            .successors
            .iter()
            .flat_map(|&id| live[id].iter().copied())
            .collect::<HashSet<_>>();
        let mut candidates = node.uses.clone();
        candidates.extend(node.definition);
        let mut slots = candidates
            .into_iter()
            .filter(|slot| {
                !uses.pinned.contains(slot)
                    && !after.contains(slot)
                    && copy_storage(function.types[*slot])
            })
            .collect::<Vec<_>>();
        slots.sort_unstable_by(|a, b| b.cmp(a));
        releases.insert(statement, slots);
    }
    insert_releases(&mut function.instructions, &releases);
}

fn insert_releases(
    body: &mut Vec<Instruction>,
    releases: &std::collections::HashMap<*const Instruction, Vec<usize>>,
) {
    // Moving a Vec preserves the statement addresses used as analysis keys.
    let mut original = std::mem::take(body);
    for statement in &mut original {
        let key = statement as *const Instruction;
        match statement {
            Instruction::If(_, yes, no) => {
                insert_releases(yes, releases);
                insert_releases(no, releases);
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => insert_releases(body, releases),
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    insert_releases(body, releases);
                }
                if let Some(body) = fallback {
                    insert_releases(body, releases);
                }
            }
            _ => {}
        }
        body.push(std::mem::replace(statement, Instruction::Noop));
        if let Some(slots) = releases.get(&key) {
            body.extend(slots.iter().map(|&slot| Instruction::Release(slot)));
        }
    }
}

fn rewrite(
    body: &mut [Instruction],
    pinned: &HashSet<usize>,
    live_after: &std::collections::HashMap<*const Instruction, HashSet<usize>>,
) {
    for statement in body {
        let key = statement as *const Instruction;
        match statement {
            Instruction::Assign(
                dst,
                Expression {
                    ty,
                    kind: Kind::Variable(src),
                },
            ) if copy_storage(*ty)
                && dst != src
                && !pinned.contains(src)
                && !live_after[&key].contains(src) =>
            {
                *statement = Instruction::Move(*dst, *src);
            }
            Instruction::If(_, yes, no) => {
                rewrite(yes, pinned, live_after);
                rewrite(no, pinned, live_after);
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => rewrite(body, pinned, live_after),
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    rewrite(body, pinned, live_after);
                }
                if let Some(body) = fallback {
                    rewrite(body, pinned, live_after);
                }
            }
            _ => {}
        }
    }
}

/// Functions proven not to mutate aggregate storage or retain a borrowed slot.
/// Unknown targets, recursion and asynchronous intrinsics keep ordinary copies.
#[derive(Default)]
pub struct SharedCalls {
    functions: HashSet<String>,
    exclusive_functions: HashSet<String>,
}
impl SharedCalls {
    pub fn infer(program: &super::Program) -> Self {
        struct Effects<'a> {
            known: &'a HashSet<String>,
            safe: bool,
            read_only: bool,
        }
        impl Visitor for Effects<'_> {
            fn statement(&mut self, statement: &Instruction) {
                match statement {
                    Instruction::SetField(_, _, _, hook) => {
                        self.read_only = false;
                        if hook.is_some() {
                            self.safe = false;
                        }
                    }
                    Instruction::SetIndex(..) | Instruction::Move(..) => self.read_only = false,
                    Instruction::Disconnect(..) | Instruction::Remove(..) => self.safe = false,
                    _ => {}
                }
            }
            fn expression(&mut self, expression: &Expression) {
                match &expression.kind {
                    Kind::Call(name, _) if self.known.contains(name) => {}
                    Kind::Convert(value)
                        if matches!(expression.ty, Type::Optional(_))
                            && (copy_storage(value.ty)
                                || matches!(value.ty, Type::Optional(_))) =>
                    {
                        self.safe = false
                    }
                    Kind::Call(..)
                    | Kind::MethodCall(..)
                    | Kind::Construct(..)
                    | Kind::EnumConstruct(..)
                    | Kind::Collection(..)
                    | Kind::Address(_)
                    | Kind::Dereference(_)
                    | Kind::Try(_)
                    | Kind::Block(..)
                    | Kind::Switch(..) => self.safe = false,
                    _ => {}
                }
            }
        }
        let mut summary = Self::default();
        loop {
            let mut added = Vec::new();
            for function in &program.functions {
                if summary.functions.contains(&function.name) {
                    continue;
                }
                let mut effects = Effects {
                    known: &summary.functions,
                    safe: true,
                    read_only: true,
                };
                visit_block(&function.instructions, &mut effects);
                // Returning a parameter slot directly would let its borrowed
                // storage escape without the normal assignment copy.
                if effects.safe && !function.result.is_some_and(|s| s < function.parameters) {
                    summary.exclusive_functions.insert(function.name.clone());
                    if effects.read_only {
                        added.push(function.name.clone());
                    }
                }
            }
            if added.is_empty() {
                break;
            }
            summary.functions.extend(added);
        }
        summary
    }

    /// All argument evaluations must preserve the snapshot that copying would
    /// have taken before later arguments execute. Calls may mutate via aliases.
    pub fn borrows(&self, name: &str, arguments: &[Expression], index: usize) -> bool {
        struct Snapshot(bool);
        impl Visitor for Snapshot {
            fn expression(&mut self, expression: &Expression) {
                if matches!(
                    expression.kind,
                    Kind::Call(..)
                        | Kind::MethodCall(..)
                        | Kind::Collection(..)
                        | Kind::Construct(..)
                        | Kind::EnumConstruct(..)
                        | Kind::Try(_)
                        | Kind::Block(..)
                        | Kind::Switch(..)
                        | Kind::Address(_)
                        | Kind::Dereference(_)
                ) {
                    self.0 = false;
                }
            }
        }
        if !self.functions.contains(name) {
            return false;
        }
        let Some(argument) = arguments.get(index) else {
            return false;
        };
        if !copy_storage(argument.ty) || !matches!(argument.kind, Kind::Variable(_)) {
            return false;
        }
        let mut snapshot = Snapshot(true);
        for argument in arguments {
            visit::visit_expression(argument, &mut snapshot);
        }
        snapshot.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(source: &str) -> super::super::Program {
        let parsed = adamantium_parser::mature::parse_modules_with_mode(
            &[(String::new(), source.into())],
            false,
        )
        .unwrap();
        super::super::check(&parsed).unwrap()
    }

    #[test]
    fn index_evaluation_keeps_replaced_storage_alive() {
        for statement in [
            "print.newline(x[index(try { x=List[9]; panic(\"a\"); })]);",
            "x[0]=index(try { x=List[9]; panic(\"a\"); }):int;",
        ] {
            let program = checked(&format!(
                "fun index(e:Optional[string]) r:u64 {{ r=1; }} fun main() {{ var x=List[1,2,3]; {statement} print.newline(x); }}"
            ));
            let main = program.functions.iter().find(|f| f.name == "main").unwrap();
            assert!(!replacement_conflicts(main).is_empty());
            assert!(replaceable_lists(main).is_empty());
        }
        let program = checked(
            "fun index(e:Optional[string]) r:u64 { r=1; } class C(pub data:List[int]) {} fun main() { var c=C(data=List[1,2,3]); print.newline(c.data[index(try { c.data=List[9]; panic(\"a\"); })]); }",
        );
        let main = program.functions.iter().find(|f| f.name == "main").unwrap();
        assert!(!replacement_conflicts(main).is_empty());
        assert!(independent_field_owners(main).is_empty());
    }

    fn transfers(source: &str) -> usize {
        struct Count(usize);
        impl Visitor for Count {
            fn statement(&mut self, statement: &Instruction) {
                if matches!(statement, Instruction::Move(..)) {
                    self.0 += 1;
                }
            }
        }
        let program = checked(source);
        let mut count = Count(0);
        for function in &program.functions {
            visit_block(&function.instructions, &mut count);
        }
        count.0
    }

    #[test]
    fn dead_source_transfers_but_live_source_keeps_value_semantics() {
        assert_eq!(
            transfers("fun main() { var x=List[1]; var y=x; y[0]=2; print.newline(y); }"),
            1
        );
        assert_eq!(
            transfers("fun main() { var x=List[1]; var y=x; y[0]=2; print.newline(x); }"),
            0
        );
        assert_eq!(
            transfers("fun main() { var x=List[List[1]]; var y=x; print.newline(y); }"),
            1
        );
        assert_eq!(
            transfers(
                "class C(pub x:int) {} fun main() { var x=List[C(x=1)]; var y=x; print.newline(y); }"
            ),
            1
        );
    }

    #[test]
    fn branches_join_and_returns_keep_the_result_live() {
        assert_eq!(
            transfers(
                "fun main(flag:bool) { var x=List[1]; if flag { var y=x; print.newline(y); } else { print.newline(x); } }"
            ),
            1
        );
        assert_eq!(
            transfers(
                "fun main(flag:bool) { var x=List[1]; if flag { var y=x; print.newline(y); } print.newline(x); }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun make() r:List[int] { r=List[1]; var x=r; return r; } fun main() { print.newline(make()); }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun make() r:List[int] { var x=List[1]; r=x; return r; } fun main() { print.newline(make()); }"
            ),
            1
        );
    }

    #[test]
    fn loop_backedges_breaks_and_continues_preserve_future_reads() {
        assert_eq!(
            transfers(
                "fun main(n:int) { var x=List[1]; for i in 0..n { var y=x; y[0]=2; print.newline(y); } }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun main(n:int) { var x=List[1]; var i=0; while i<n { var y=x; i=i+1; continue; } print.newline(x); }"
            ),
            0
        );
        assert_eq!(
            transfers("fun main() { var x=List[1]; loop { var y=x; break; } print.newline(x); }"),
            0
        );
        assert_eq!(
            transfers("fun main() { var x=List[1]; loop { var y=x; print.newline(y); break; } }"),
            1
        );
        assert_eq!(
            transfers(
                "fun main(n:int) { for i in 0..n { var x=List[1]; var y=x; print.newline(y); } }"
            ),
            1
        );
    }

    #[test]
    fn aliases_offsets_and_caught_errors_preserve_storage() {
        assert_eq!(
            transfers(
                "fun main() { var x=List[1]; var alias=x.as_variable; var y=x; print.newline(alias); }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun main() { var x=List[1]; var address=x.offset; var y=x; print.newline(y); }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun main() { var x=List[1]; var failure=try { var y=x; print.newline(y[2]); }; print.newline(x); }"
            ),
            0
        );
        assert_eq!(
            transfers(
                "fun read(x:List[int]) r:int { var y=x; r=y[0]; } fun main() { print.newline(read(List[1])); }"
            ),
            0
        );
    }

    fn borrow(source: &str, target: &str) -> bool {
        let program = checked(source);
        let shared = SharedCalls::infer(&program);
        let argument = Expression {
            ty: Type::List(Type::I64.id()),
            kind: Kind::Variable(0),
        };
        shared.borrows(target, &[argument], 0)
    }

    #[test]
    fn shared_calls_follow_read_only_callees_but_reject_mutation_and_unknown_effects() {
        assert!(borrow(
            "fun read(x:List[int]) r:int { r=x[0]; } fun main() {}",
            "read"
        ));
        assert!(borrow(
            "fun leaf(x:List[int]) r:int { r=x[0]; } fun read(x:List[int]) r:int { r=leaf(x); } fun main() {}",
            "read"
        ));
        assert!(!borrow(
            "fun read(x:List[int]) r:None { x[0]=2; } fun main() {}",
            "read"
        ));
        assert!(!borrow(
            "fun change(x:List[int]) r:None { x[0]=2; } fun read(x:List[int]) r:None { change(x); } fun main() {}",
            "read"
        ));
        assert!(!borrow(
            "fun read(x:List[int]) r:int { r=read(x); } fun main() {}",
            "read"
        ));
        assert!(!borrow("fun main() {}", "$async.spawn"));
    }

    #[test]
    fn effectful_later_arguments_cannot_change_a_borrowed_snapshot() {
        let program = checked("fun read(x:List[int], y:int) r:int { r=x[0]+y; } fun main() {}");
        let shared = SharedCalls::infer(&program);
        let argument = Expression {
            ty: Type::List(Type::I64.id()),
            kind: Kind::Variable(0),
        };
        let effect = Expression {
            ty: Type::I64,
            kind: Kind::Call("mutate".into(), vec![]),
        };
        assert!(!shared.borrows("read", &[argument.clone(), effect], 0));
        let scalar = Expression {
            ty: Type::I64,
            kind: Kind::Variable(1),
        };
        assert!(shared.borrows("read", &[argument, scalar], 0));
    }
}

/// Argument copies are retained when an exclusive/shared overlap is detected.
/// Inference must resolve conflicts without rejecting valid value-copy programs.
#[derive(Default)]
pub struct ExclusiveCalls {
    arguments: HashSet<usize>,
}
impl ExclusiveCalls {
    pub fn infer(function: &Function, summaries: &SharedCalls) -> Self {
        let mut uses = Uses::default();
        visit_block(&function.instructions, &mut uses);
        if uses.exceptional {
            return Self::default();
        }
        uses.pinned.extend(0..function.parameters);
        let (nodes, live) = liveness(function);
        let mut index = std::collections::HashMap::new();
        index_statements(&function.instructions, &mut index);
        let mut plan = Self::default();
        for node in &nodes {
            let Some(key) = node.statement else {
                continue;
            };
            // Whole-statement calls have no later operand evaluation that
            // could observe the argument before the statement ends.
            let expression = match index[&key] {
                Instruction::Assign(_, e) | Instruction::Call(e) | Instruction::Print(e, _) => e,
                _ => continue,
            };
            let Kind::Call(name, arguments) = &expression.kind else {
                continue;
            };
            if !summaries.exclusive_functions.contains(name)
                || summaries.functions.contains(name)
                || !arguments.iter().all(|arg| {
                    matches!(
                        arg.kind,
                        Kind::Variable(_) | Kind::Constant(_) | Kind::String(_)
                    )
                })
            {
                continue;
            }
            let after = node
                .successors
                .iter()
                .flat_map(|&id| live[id].iter().copied())
                .collect::<HashSet<_>>();
            for argument in arguments {
                let Kind::Variable(slot) = argument.kind else {
                    continue;
                };
                if copy_storage(argument.ty)
                    && !uses.pinned.contains(&slot)
                    && !after.contains(&slot)
                    && arguments
                        .iter()
                        .filter(|arg| matches!(arg.kind, Kind::Variable(s) if s == slot))
                        .count()
                        == 1
                {
                    plan.arguments
                        .insert(argument as *const Expression as usize);
                }
            }
        }
        plan
    }

    pub fn borrows(&self, argument: &Expression) -> bool {
        self.arguments
            .contains(&(argument as *const Expression as usize))
    }
}

fn index_statements<'a>(
    body: &'a [Instruction],
    index: &mut std::collections::HashMap<*const Instruction, &'a Instruction>,
) {
    for statement in body {
        index.insert(statement, statement);
        match statement {
            Instruction::If(_, yes, no) => {
                index_statements(yes, index);
                index_statements(no, index);
            }
            Instruction::While(_, body)
            | Instruction::Until(_, body)
            | Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => index_statements(body, index),
            Instruction::Match(_, arms, fallback) => {
                for (_, body) in arms {
                    index_statements(body, index);
                }
                if let Some(body) = fallback {
                    index_statements(body, index);
                }
            }
            _ => {}
        }
    }
}

/// Check all possible offset origins at CFG joins, rather than retaining only
/// the last branch visited by the recursive type checker.
pub(super) fn validate_references(function: &Function) -> Result<(), (usize, usize)> {
    let mut uses = Uses::default();
    visit_block(&function.instructions, &mut uses);
    if uses.exceptional
        || !function
            .types
            .iter()
            .any(|ty| matches!(ty, Type::Offset(_)))
    {
        return Ok(());
    }
    #[derive(Clone, PartialEq, Eq)]
    struct State {
        origins: Vec<HashSet<usize>>,
        removed: HashSet<usize>,
    }
    struct Dereferences<'a> {
        state: &'a State,
        invalid: Option<usize>,
    }
    impl Visitor for Dereferences<'_> {
        fn expression(&mut self, e: &Expression) {
            if let Kind::Dereference(value) = &e.kind {
                let origins = match value.kind {
                    Kind::Variable(slot) => self.state.origins[slot].clone(),
                    Kind::Address(slot) => HashSet::from([slot]),
                    _ => HashSet::new(),
                };
                if let Some(slot) = origins.intersection(&self.state.removed).min() {
                    self.invalid = Some(*slot);
                }
            }
        }
    }
    let mut nodes = vec![Node {
        statement: None,
        uses: HashSet::new(),
        definition: None,
        successors: vec![],
    }];
    let entry = graph(&function.instructions, 0, None, &mut nodes, function.result);
    let mut index = std::collections::HashMap::new();
    index_statements(&function.instructions, &mut index);
    let mut states = vec![None; nodes.len()];
    states[entry] = Some(State {
        origins: vec![HashSet::new(); function.types.len()],
        removed: HashSet::new(),
    });
    let mut pending = std::collections::VecDeque::from([entry]);
    while let Some(id) = pending.pop_front() {
        let mut state = states[id]
            .clone()
            .expect("only reachable states are queued");
        let node = &nodes[id];
        if let Some(key) = node.statement {
            let statement = index[&key];
            let mut check = Dereferences {
                state: &state,
                invalid: None,
            };
            visit_inputs(statement, &mut check);
            if let Some(target) = check.invalid {
                let top = function
                    .instructions
                    .iter()
                    .position(|top| {
                        let mut subtree = std::collections::HashMap::new();
                        index_statements(std::slice::from_ref(top), &mut subtree);
                        subtree.contains_key(&key)
                    })
                    .expect("CFG node belongs to function");
                return Err((top, target));
            }
            match statement {
                Instruction::Assign(slot, value) => {
                    let origins = match value.kind {
                        Kind::Address(target) => HashSet::from([target]),
                        Kind::Variable(source) if matches!(value.ty, Type::Offset(_)) => {
                            state.origins[source].clone()
                        }
                        _ => HashSet::new(),
                    };
                    state.origins[*slot] = origins;
                    state.removed.remove(slot);
                }
                Instruction::Disconnect(dst, src) => {
                    state.origins[*dst] = state.origins[*src].clone();
                    state.removed.remove(dst);
                }
                Instruction::Remove(
                    Expression {
                        kind: Kind::Variable(slot),
                        ..
                    },
                    _,
                ) => {
                    state.removed.insert(*slot);
                }
                _ => {}
            }
        }
        for &successor in &node.successors {
            let changed = if let Some(previous) = &mut states[successor] {
                let old = previous.clone();
                for (origins, incoming) in previous.origins.iter_mut().zip(&state.origins) {
                    origins.extend(incoming);
                }
                previous.removed.extend(&state.removed);
                *previous != old
            } else {
                states[successor] = Some(state.clone());
                true
            };
            if changed {
                pending.push_back(successor);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod phase2_tests {
    use super::*;

    fn checked(source: &str) -> super::super::Program {
        let parsed = adamantium_parser::mature::parse_modules_with_mode(
            &[(String::new(), source.into())],
            false,
        )
        .unwrap();
        super::super::check(&parsed).unwrap()
    }

    fn exclusive(source: &str) -> usize {
        let program = checked(source);
        let summary = SharedCalls::infer(&program);
        let main = program.functions.iter().find(|f| f.name == "main").unwrap();
        let plan = ExclusiveCalls::infer(main, &summary);
        struct Count<'a>(&'a ExclusiveCalls, usize);
        impl Visitor for Count<'_> {
            fn expression(&mut self, e: &Expression) {
                self.1 += usize::from(self.0.borrows(e));
            }
        }
        let mut count = Count(&plan, 0);
        visit_block(&main.instructions, &mut count);
        count.1
    }

    #[test]
    fn exclusive_access_requires_dead_unaliased_arguments() {
        let modify = "fun modify(x:List[int]) r:int { x[0]=9; r=x[0]; }";
        assert_eq!(
            exclusive(&format!(
                "{modify} fun main() {{ var x=List[1]; print.newline(modify(x)); }}"
            )),
            1
        );
        assert_eq!(
            exclusive(&format!(
                "{modify} fun main() {{ var x=List[1]; print.newline(modify(x)); print.newline(x); }}"
            )),
            0
        );
        assert_eq!(
            exclusive(&format!(
                "{modify} fun main() {{ var x=List[1]; var p=x.offset; print.newline(modify(x)); }}"
            )),
            0
        );
        assert_eq!(
            exclusive(
                "fun modify(x:List[int], y:List[int]) r:int { x[0]=9; r=y[0]; } fun main() { var x=List[1]; print.newline(modify(x,x)); }"
            ),
            0
        );
        assert_eq!(
            exclusive(
                "fun modify(x:List[int], y:List[int]) r:int { x[0]=9; r=y[0]; } fun main() { var x=List[1]; var y=x.as_variable; print.newline(modify(x,y)); }"
            ),
            0
        );
    }

    #[test]
    fn class_storage_moves_and_read_only_borrowing_preserve_field_semantics() {
        let program = checked(
            "class Child(pub n:int) {} class Parent(pub &child:Child) {} fun read(x:Parent) r:int { r=x.child.n; } fun main() { var x=Parent(child=Child(n=1)); var y=x; print.newline(read(y)); }",
        );
        let main = program.functions.iter().find(|f| f.name == "main").unwrap();
        assert!(
            main.instructions
                .iter()
                .any(|s| matches!(s, Instruction::Move(..)))
        );
        assert!(
            main.instructions
                .iter()
                .any(|s| matches!(s, Instruction::Release(_)))
        );
        let summary = SharedCalls::infer(&program);
        let argument = Expression {
            ty: Type::Class(1),
            kind: Kind::Variable(0),
        };
        assert!(summary.borrows("read", &[argument], 0));
        assert_eq!(
            exclusive(
                "class C(pub n:int) {} fun change(x:C) r:int { x.n=2; r=x.n; } fun main() { var x=C(n=1); print.newline(change(x)); }"
            ),
            1
        );
        assert_eq!(
            exclusive(
                "class C(pub n:int) { fun __change__() {} } fun change(x:C) r:int { x.n=2; r=x.n; } fun main() { var x=C(n=1); print.newline(change(x)); }"
            ),
            0
        );
    }

    #[test]
    fn offsets_pin_their_targets_against_early_release() {
        let program = checked(
            "class C(pub n:int) {} fun main() { var x=C(n=1); var p=x.offset; print.newline(p.by_offset); }",
        );
        let main = program.functions.iter().find(|f| f.name == "main").unwrap();
        assert!(
            !main
                .instructions
                .iter()
                .any(|s| matches!(s, Instruction::Release(0)))
        );
    }

    #[test]
    fn reference_origins_merge_at_branches_and_loop_backedges() {
        for source in [
            "fun main(flag:bool) { var x=1; var y=2; var p=y.offset; if flag { p=x.offset; } else { p=y.offset; } x.remove; print.newline(p.by_offset); }",
            "fun main(n:int) { var x=1; var y=2; var p=x.offset; for i in 0..n { p=y.offset; } x.remove; print.newline(p.by_offset); }",
        ] {
            let parsed = adamantium_parser::mature::parse_modules_with_mode(
                &[(String::new(), source.into())],
                false,
            )
            .unwrap();
            let diagnostic = super::super::check_diagnostic(&parsed, source)
                .err()
                .unwrap();
            assert!(
                diagnostic.message.contains("another control-flow path"),
                "{}",
                diagnostic.message
            );
            assert_eq!(diagnostic.secondary.len(), 1);
        }
        checked(
            "fun main(flag:bool) { var x=1; var y=2; var p=y.offset; if flag { p=x.offset; } else { p=y.offset; } print.newline(p.by_offset); }",
        );
    }
}

/// Class result slots have no valid zero value. Check definite initialization
/// over the same CFG before enabling heap returns in ownership mode.
pub(super) fn validate_class_result(function: &Function) -> Result<(), String> {
    let Some(result) = function
        .result
        .filter(|&slot| matches!(function.types[slot], Type::Class(_)))
    else {
        return Ok(());
    };
    let mut nodes = vec![Node {
        statement: None,
        uses: HashSet::from([result]),
        definition: None,
        successors: vec![],
    }];
    let entry = graph(&function.instructions, 0, None, &mut nodes, function.result);
    let mut statements = std::collections::HashMap::new();
    index_statements(&function.instructions, &mut statements);
    let mut states = vec![None; nodes.len()];
    states[entry] = Some(result < function.parameters);
    let mut pending = std::collections::VecDeque::from([entry]);
    while let Some(id) = pending.pop_front() {
        let mut initialized = states[id].expect("only reached nodes are queued");
        let node = &nodes[id];
        if node.uses.contains(&result) && !initialized {
            return Err(format!(
                "class result in '{}' may be read before initialization; initialize it on every returning path",
                function.name
            ));
        }
        if let Some(key) = node.statement {
            match statements[&key] {
                Instruction::Assign(slot, _) | Instruction::Disconnect(slot, _)
                    if *slot == result =>
                {
                    initialized = true
                }
                Instruction::Move(dst, src) => {
                    if *src == result {
                        initialized = false;
                    }
                    if *dst == result {
                        initialized = true;
                    }
                }
                Instruction::Release(slot) if *slot == result => initialized = false,
                Instruction::Remove(
                    Expression {
                        kind: Kind::Variable(slot),
                        ..
                    },
                    _,
                ) if *slot == result => initialized = false,
                _ => {}
            }
        }
        for &successor in &node.successors {
            let merged = states[successor].is_none_or(|old| old) && initialized;
            if states[successor] != Some(merged) {
                states[successor] = Some(merged);
                pending.push_back(successor);
            }
        }
    }
    Ok(())
}
