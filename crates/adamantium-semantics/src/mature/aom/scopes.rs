//! Eligibility and transfer plans for deterministic allocation scopes. Returned
//! graphs and outer try slots transfer before reclamation; ancestor storage
//! borrowed by a child scope is never destroyed there.
use super::{Expression, Instruction, Kind, Type, visit};
use std::collections::{HashMap, HashSet};
use visit::{Visitor, visit_block};

pub fn heap(ty: Type) -> bool {
    matches!(
        ty,
        Type::List(_)
            | Type::Class(_)
            | Type::Enum(_)
            | Type::Optional(_)
            | Type::Task(_)
            | Type::Actor(_)
            | Type::Channel(_)
    )
}

pub(super) fn contains_offset(ty: Type) -> bool {
    match ty {
        Type::Offset(_) => true,
        Type::List(inner) | Type::Optional(inner) | Type::Task(inner) | Type::Channel(inner) => {
            Type::from_id(inner).is_some_and(contains_offset)
        }
        _ => false,
    }
}

fn counts(body: &[Instruction]) -> HashMap<usize, usize> {
    struct Counts(HashMap<usize, usize>);
    impl Visitor for Counts {
        fn statement(&mut self, s: &Instruction) {
            match s {
                Instruction::Assign(slot, _)
                | Instruction::Release(slot)
                | Instruction::Clamp(slot, ..)
                | Instruction::For(slot, ..)
                | Instruction::ForEach(slot, ..) => {
                    *self.0.entry(*slot).or_default() += 1;
                }
                Instruction::Move(dst, src) | Instruction::Disconnect(dst, src) => {
                    *self.0.entry(*dst).or_default() += 1;
                    *self.0.entry(*src).or_default() += 1;
                }
                _ => {}
            }
        }
        fn expression(&mut self, e: &Expression) {
            if let Kind::Variable(slot) | Kind::Address(slot) = e.kind {
                *self.0.entry(slot).or_default() += 1;
            }
        }
    }
    let mut result = Counts(HashMap::new());
    visit_block(body, &mut result);
    result.0
}

fn function_counts(function: &super::Function) -> HashMap<usize, usize> {
    let mut result = counts(&function.instructions);
    // The implicit return is an observation outside every nested region.
    if let Some(slot) = function.result {
        *result.entry(slot).or_default() += 1;
    }
    result
}

fn repeated_contexts(program: &super::super::Program) -> (HashSet<String>, HashSet<String>, bool) {
    struct Calls<'a> {
        classes: &'a [super::super::ClassInfo],
        depth: usize,
        all: HashSet<String>,
        direct: HashSet<String>,
        repeated: HashSet<String>,
        asynchronous: bool,
    }
    impl Calls<'_> {
        fn call(&mut self, name: &str) {
            self.direct.insert(name.into());
            self.implicit(name);
        }
        fn implicit(&mut self, name: &str) {
            self.all.insert(name.into());
            if self.depth != 0 {
                self.repeated.insert(name.into());
            }
            self.asynchronous |= name.starts_with("$async.");
        }
    }
    impl Visitor for Calls<'_> {
        fn statement(&mut self, s: &Instruction) {
            if loop_statement(s) {
                self.depth += 1;
            }
        }
        fn leave_statement(&mut self, s: &Instruction) {
            if loop_statement(s) {
                self.depth -= 1;
            }
        }
        fn expression(&mut self, e: &Expression) {
            match &e.kind {
                Kind::Call(name, _)
                | Kind::MethodCall(name, _, _)
                | Kind::Construct(_, _, Some(name)) => self.call(name),
                _ => {}
            }
            if let Type::Class(id) = e.ty
                && let Some(hook) = &self.classes[id as usize].remove_hook
            {
                self.implicit(&hook.clone());
            }
        }
    }
    let mut graph = HashMap::new();
    let mut direct_graph = HashMap::new();
    let mut repeated = HashSet::new();
    let mut asynchronous = false;
    for function in &program.functions {
        let mut calls = Calls {
            classes: &program.classes,
            depth: 0,
            all: HashSet::new(),
            direct: HashSet::new(),
            repeated: HashSet::new(),
            asynchronous: false,
        };
        visit_block(&function.instructions, &mut calls);
        graph.insert(function.name.clone(), calls.all);
        direct_graph.insert(function.name.clone(), calls.direct);
        repeated.extend(calls.repeated);
        asynchronous |= calls.asynchronous;
    }
    let mut loop_repeated = repeated.clone();
    // Recursive helpers can replace the same surviving owner repeatedly even
    // without a syntactic loop. Their transitive callees need the same proof.
    // Implicit hook dependencies are not calls: reading self must not make a
    // destructor recursive. Keep them only for downstream repeated propagation.
    for name in direct_graph.keys() {
        let mut pending = direct_graph[name].iter().collect::<Vec<_>>();
        let mut seen = HashSet::new();
        while let Some(call) = pending.pop() {
            if call == name {
                repeated.insert(name.clone());
                break;
            }
            if seen.insert(call)
                && let Some(calls) = direct_graph.get(call)
            {
                pending.extend(calls);
            }
        }
    }
    for roots in [&mut repeated, &mut loop_repeated] {
        let mut pending = roots.iter().cloned().collect::<Vec<_>>();
        while let Some(function) = pending.pop() {
            if let Some(calls) = graph.get(&function) {
                for call in calls {
                    if roots.insert(call.clone()) {
                        pending.push(call.clone());
                    }
                }
            }
        }
    }
    (repeated, loop_repeated, asynchronous)
}
fn loop_statement(s: &Instruction) -> bool {
    matches!(
        s,
        Instruction::While(..)
            | Instruction::Until(..)
            | Instruction::Loop(..)
            | Instruction::For(..)
            | Instruction::ForEach(..)
    )
}

fn constructor_keeps_receiver(function: &super::Function) -> bool {
    struct Rebinds(bool);
    impl Visitor for Rebinds {
        fn statement(&mut self, s: &Instruction) {
            self.0 |= matches!(
                s,
                Instruction::Assign(0, _)
                    | Instruction::Move(0, _)
                    | Instruction::Disconnect(0, _)
                    | Instruction::Release(0)
                    | Instruction::Remove(
                        Expression {
                            kind: Kind::Variable(0),
                            ..
                        },
                        _
                    )
            );
        }
    }
    let mut rebinds = Rebinds(false);
    visit_block(&function.instructions, &mut rebinds);
    !rebinds.0
}

/// The backend must use allocation scopes only after this check succeeds.
/// Source metadata is required because unused lifecycle hooks are absent from
/// construction/removal instructions but still require destruction semantics.
pub fn validate(
    program: &super::super::Program,
    source: &crate::syntax::Program,
) -> Result<(), String> {
    let reject = |reason: &str| {
        format!(
            "ownership mode: {reason}; use garbage-collector='normal' or 'none' for this program"
        )
    };
    super::super::async_check::validate_workers(
        source,
        &program.functions,
        &std::cell::Cell::new(None),
        true,
    )?;
    if program
        .classes
        .iter()
        .any(|class| class.fields.iter().any(|field| contains_offset(field.ty)))
    {
        return Err(reject("offsets cannot be stored in owned class fields"));
    }
    // Shared channel/task handles are intentionally not deep-copied. Reject a
    // payload that can retain its own queue/result through those handles: Arc
    // snapshot ownership alone cannot reclaim that cycle.
    fn handle_cycle(
        ty: Type,
        classes: &[super::super::ClassInfo],
        path: &mut HashMap<u32, usize>,
        handles: usize,
    ) -> bool {
        match ty {
            Type::List(inner) | Type::Optional(inner) => {
                Type::from_id(inner).is_some_and(|ty| handle_cycle(ty, classes, path, handles))
            }
            Type::Task(inner) | Type::Channel(inner) => {
                Type::from_id(inner).is_some_and(|ty| handle_cycle(ty, classes, path, handles + 1))
            }
            Type::Actor(id) => handle_cycle(Type::Class(id), classes, path, handles + 1),
            Type::Class(id) => {
                if let Some(previous) = path.get(&id) {
                    return handles > *previous;
                }
                path.insert(id, handles);
                let found = classes[id as usize]
                    .fields
                    .iter()
                    .any(|field| handle_cycle(field.ty, classes, path, handles));
                path.remove(&id);
                found
            }
            _ => false,
        }
    }
    if (0..program.classes.len()).any(|id| {
        handle_cycle(
            Type::Class(id as u32),
            &program.classes,
            &mut HashMap::new(),
            0,
        )
    }) {
        return Err(reject(
            "an async handle can retain its own payload graph; use channel/task payloads without a handle back to their own type",
        ));
    }
    if !program.package_functions.is_empty() {
        return Err(reject("package calls are not supported yet"));
    }
    let calls = program
        .functions
        .iter()
        .map(|f| f.name.as_str())
        .collect::<HashSet<_>>();
    let (repeated, loop_repeated, asynchronous) = repeated_contexts(program);
    let constructors = source
        .classes
        .iter()
        .flat_map(|class| &class.methods)
        .filter(|method| method.name == "__new__")
        .map(|method| method.function.as_str())
        .collect::<HashSet<_>>();
    let removal_hooks = program
        .classes
        .iter()
        .filter_map(|class| class.remove_hook.as_deref())
        .collect::<HashSet<_>>();
    // Cleanup must finish in one poll. Validate transitive helper calls rather
    // than allowing a hook to suspend, spawn work, or depend on a worker wait.
    let mut pending = removal_hooks.iter().copied().collect::<Vec<_>>();
    let mut seen = HashSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name) {
            continue;
        }
        if let Some(function) = program.functions.iter().find(|f| f.name == name) {
            // Collect owned names because Visitor expression borrows are temporary.
            struct Scan {
                calls: Vec<String>,
                invalid: bool,
            }
            impl Visitor for Scan {
                fn expression(&mut self, e: &Expression) {
                    match &e.kind {
                        Kind::Call(name, _)
                        | Kind::MethodCall(name, _, _)
                        | Kind::Construct(_, _, Some(name)) => {
                            self.invalid |= name.starts_with("$async.");
                            self.calls.push(name.clone());
                        }
                        _ => {}
                    }
                }
            }
            let mut scan = Scan {
                calls: Vec::new(),
                invalid: false,
            };
            visit_block(&function.instructions, &mut scan);
            if scan.invalid {
                return Err(reject(
                    "removal hooks cannot invoke async operations; cleanup cannot suspend or spawn work",
                ));
            }
            for call in scan.calls {
                if let Some(function) = program.functions.iter().find(|f| f.name == call) {
                    pending.push(function.name.as_str());
                }
            }
        }
    }
    for function in &program.functions {
        super::validate_class_result(function).map_err(|error| reject(&error))?;
        if function
            .types
            .iter()
            .any(|&ty| !matches!(ty, Type::Offset(_)) && contains_offset(ty))
        {
            return Err(reject(
                "offsets cannot be stored in owned containers or handles",
            ));
        }
        if function
            .types
            .iter()
            .any(|ty| matches!(ty, Type::Offset(_)))
        {
            struct HasTry(bool);
            impl Visitor for HasTry {
                fn expression(&mut self, e: &Expression) {
                    self.0 |= matches!(e.kind, Kind::Try(_));
                }
            }
            let mut exceptional = HasTry(false);
            visit_block(&function.instructions, &mut exceptional);
            if exceptional.0 {
                return Err(reject(
                    "offsets across exceptional control flow are not supported yet",
                ));
            }
        }
        let global = function_counts(function);
        let mut check = Check {
            types: &function.types,
            worker: source.functions.iter().any(|f| {
                f.name == function.name
                    && matches!(
                        f.async_kind,
                        crate::syntax::AsyncKind::Function | crate::syntax::AsyncKind::Listener
                    )
            }),
            iterator_roots: super::iterator_roots(function),
            removal_hooks: &removal_hooks,
            constructors: &constructors,
            fresh_constructor: constructors.contains(function.name.as_str())
                && !loop_repeated.contains(&function.name)
                && constructor_keeps_receiver(function),
            repeated: repeated.contains(&function.name),
            asynchronous,
            loop_depth: 0,
            replaceable: super::replaceable_lists(function),
            field_owners: super::independent_field_owners(function),
            calls: &calls,
            global: &global,
            error: None,
            catching: 0,
            classes: program.classes.len(),
        };
        visit_block(&function.instructions, &mut check);
        if let Some(error) = check.error {
            return Err(reject(&format!("{}: {error}", function.name)));
        }
    }
    super::lifetimes::validate(&program.functions).map_err(|error| reject(&error))
}

/// Audited synchronous-native contracts. Input and RNG results are registered
/// in the current allocation scope. Async boundaries deep-copy native payloads
/// into isolated Owned values and export results into the calling scope.
fn native_contract(name: &str, functions: &HashSet<&str>, classes: usize) -> bool {
    if name == "$input" || adamantium_types::random::decode(name).is_some() {
        return true;
    }
    if let Some(target) = name
        .strip_prefix("$async.create.")
        .or_else(|| name.strip_prefix("$async.listen."))
    {
        return functions.contains(target);
    }
    if let Some(ty) = name.strip_prefix("$async.channel.") {
        return ty.parse::<u32>().ok().and_then(Type::from_id).is_some();
    }
    if let Some(class) = name.strip_prefix("$async.spawn_class.") {
        // Class existence and transferability are checked by semantic async analysis.
        return class.parse::<usize>().is_ok_and(|id| id < classes);
    }
    matches!(
        name,
        "$async.configure"
            | "$async.spawn"
            | "$async.await"
            | "$async.cancel"
            | "$async.is_finished"
            | "$async.state"
            | "$async.error"
            | "$async.sleep"
            | "$async.yield"
            | "$async.send"
            | "$async.receive"
            | "$async.close"
            | "$async.join"
            | "$async.spawn_many"
            | "$async.shutdown"
            | "$async.current_worker"
            | "$async.current_task"
    )
}

struct Check<'a> {
    // Annotated bodies execute only through the isolated Owned interpreter.
    // Ordinary helpers may also be called natively and retain native checks.
    worker: bool,
    iterator_roots: HashSet<usize>,
    removal_hooks: &'a HashSet<&'a str>,
    constructors: &'a HashSet<&'a str>,
    fresh_constructor: bool,
    repeated: bool,
    asynchronous: bool,
    loop_depth: usize,
    replaceable: HashSet<usize>,
    field_owners: HashSet<usize>,
    types: &'a [Type],
    calls: &'a HashSet<&'a str>,
    global: &'a HashMap<usize, usize>,
    error: Option<String>,
    catching: usize,
    classes: usize,
}

fn escaping_slots(
    types: &[Type],
    global: &HashMap<usize, usize>,
    body: &[Instruction],
) -> Vec<usize> {
    let local = counts(body);
    struct Writes<'a> {
        types: &'a [Type],
        slots: HashSet<usize>,
    }
    impl Visitor for Writes<'_> {
        fn statement(&mut self, s: &Instruction) {
            let slot = match s {
                Instruction::Assign(slot, _)
                | Instruction::Move(slot, _)
                | Instruction::Disconnect(slot, _) => Some(*slot),
                _ => None,
            };
            if let Some(slot) = slot
                && (heap(self.types[slot]) || matches!(self.types[slot], Type::Offset(_)))
            {
                self.slots.insert(slot);
            }
        }
    }
    let mut writes = Writes {
        types,
        slots: HashSet::new(),
    };
    visit_block(body, &mut writes);
    let mut slots = writes
        .slots
        .into_iter()
        .filter(|slot| global.get(slot) != local.get(slot))
        .collect::<Vec<_>>();
    slots.sort_unstable();
    slots
}

/// Serialize the worker's existing typed ownership plans. Region-local Release
/// suffixes are interpreted as non-suspending cleanup on every block exit.
/// No worker heap pointers or compiler addresses enter the image.
pub fn worker_image(program: &super::super::Program, ownership: bool) -> Vec<u8> {
    if !ownership {
        return program.async_image_for_ownership(false);
    }
    struct Regions<'a> {
        types: &'a [Type],
        parameters: usize,
        result: Option<usize>,
        global: HashMap<usize, usize>,
    }
    impl Regions<'_> {
        fn expression(&self, e: &mut Expression) {
            match &mut e.kind {
                Kind::Try(body) => self.block(body, true),
                Kind::Block(body, result, _) => {
                    self.block(body, true);
                    self.expression(result);
                }
                Kind::Negate(a)
                | Kind::Not(a)
                | Kind::Test(_, a)
                | Kind::Convert(a)
                | Kind::Unwrap(a, _)
                | Kind::ListLength(a, _, _)
                | Kind::Field(a, _)
                | Kind::EnumField(a, _, _)
                | Kind::EnumTag(a)
                | Kind::Dereference(a) => self.expression(a),
                Kind::Binary(_, a, b)
                | Kind::Compare(_, a, b)
                | Kind::Logical(_, a, b)
                | Kind::Index(a, b, _) => {
                    self.expression(a);
                    self.expression(b);
                }
                Kind::Call(_, args)
                | Kind::Construct(_, args, _)
                | Kind::EnumConstruct(_, _, args)
                | Kind::Collection(_, _, _, args, _)
                | Kind::List(args) => {
                    for arg in args {
                        self.expression(arg);
                    }
                }
                Kind::MethodCall(_, object, args) => {
                    self.expression(object);
                    for arg in args {
                        self.expression(arg);
                    }
                }
                Kind::Switch(subject, _, arms, fallback) => {
                    self.expression(subject);
                    for (condition, bindings, guard, result) in arms {
                        self.expression(condition);
                        self.block(bindings, false);
                        if let Some(guard) = guard {
                            self.expression(guard);
                        }
                        self.expression(result);
                    }
                    if let Some(fallback) = fallback {
                        self.expression(fallback);
                    }
                }
                Kind::Constant(_) | Kind::Variable(_) | Kind::Address(_) | Kind::String(_) => {}
            }
        }
        fn block(&self, body: &mut Vec<Instruction>, region: bool) {
            struct Writes(HashSet<usize>);
            impl Visitor for Writes {
                fn statement(&mut self, s: &Instruction) {
                    if let Instruction::Assign(slot, _)
                    | Instruction::Move(slot, _)
                    | Instruction::Disconnect(slot, _) = s
                    {
                        self.0.insert(*slot);
                    }
                }
            }
            // Compute before rewriting descendants: the same outside-observation
            // plan drives native promotion and worker root retention.
            let mut releases = Vec::new();
            if region {
                let escaping = escaping_slots(self.types, &self.global, body);
                let mut writes = Writes(HashSet::new());
                visit_block(body, &mut writes);
                releases = writes
                    .0
                    .into_iter()
                    .filter(|&slot| {
                        slot >= self.parameters
                            && self.result != Some(slot)
                            && heap(self.types[slot])
                            && !escaping.contains(&slot)
                    })
                    .collect();
                releases.sort_unstable_by(|a, b| b.cmp(a));
            }
            for s in body.iter_mut() {
                match s {
                    Instruction::Assign(_, e)
                    | Instruction::Remove(e, _)
                    | Instruction::Print(e, _)
                    | Instruction::Call(e)
                    | Instruction::Message(e, _, _)
                    | Instruction::Exit(Some(e)) => self.expression(e),
                    Instruction::Clamp(_, a, b) | Instruction::SetField(a, _, b, _) => {
                        self.expression(a);
                        self.expression(b);
                    }
                    Instruction::SetIndex(a, b, c, _) => {
                        self.expression(a);
                        self.expression(b);
                        self.expression(c);
                    }
                    Instruction::If(e, yes, no) => {
                        self.expression(e);
                        self.block(yes, true);
                        self.block(no, true);
                    }
                    Instruction::While(e, b)
                    | Instruction::Until(e, b)
                    | Instruction::ForEach(_, e, b) => {
                        self.expression(e);
                        self.block(b, true);
                    }
                    Instruction::Loop(b) => self.block(b, true),
                    Instruction::For(_, a, b, body, _) => {
                        self.expression(a);
                        self.expression(b);
                        self.block(body, true);
                    }
                    Instruction::Match(e, arms, fallback) => {
                        self.expression(e);
                        for (e, b) in arms {
                            self.expression(e);
                            self.block(b, true);
                        }
                        if let Some(b) = fallback {
                            self.block(b, true);
                        }
                    }
                    Instruction::Noop
                    | Instruction::Disconnect(..)
                    | Instruction::Move(..)
                    | Instruction::Release(_)
                    | Instruction::Break
                    | Instruction::Continue
                    | Instruction::Return
                    | Instruction::Exit(None) => {}
                }
            }
            body.extend(releases.into_iter().map(Instruction::Release));
        }
    }
    let mut image = program.clone();
    for function in &mut image.functions {
        let regions = Regions {
            types: &function.types,
            parameters: function.parameters,
            result: function.result,
            global: function_counts(function),
        };
        regions.block(&mut function.instructions, false);
    }
    image.async_image()
}

/// Heap slots that remain observable after a try region. Both successful and
/// exceptional cleanup must promote their current graphs before ending it.
/// Keys identify expressions in this function; recompute after IR mutations.
pub fn try_promotions(function: &super::Function) -> HashMap<usize, Vec<usize>> {
    struct Regions<'a> {
        types: &'a [Type],
        global: HashMap<usize, usize>,
        regions: HashMap<usize, Vec<usize>>,
    }
    impl Visitor for Regions<'_> {
        fn expression(&mut self, e: &Expression) {
            if let Kind::Try(body) = &e.kind {
                self.regions.insert(
                    e as *const Expression as usize,
                    escaping_slots(self.types, &self.global, body),
                );
            }
        }
    }
    let mut regions = Regions {
        types: &function.types,
        global: function_counts(function),
        regions: HashMap::new(),
    };
    visit_block(&function.instructions, &mut regions);
    regions.regions
}

/// Promotion plans for lexical conditional scopes, keyed by final-IR body identity.
pub fn branch_promotions(function: &super::Function) -> HashMap<usize, Vec<usize>> {
    struct Branches<'a> {
        types: &'a [Type],
        global: HashMap<usize, usize>,
        plans: HashMap<usize, Vec<usize>>,
    }
    impl Branches<'_> {
        fn insert(&mut self, body: &[Instruction]) {
            self.plans.insert(
                body.as_ptr() as usize,
                escaping_slots(self.types, &self.global, body),
            );
        }
    }
    impl Visitor for Branches<'_> {
        fn statement(&mut self, s: &Instruction) {
            match s {
                Instruction::If(_, yes, no) => {
                    self.insert(yes);
                    self.insert(no);
                }
                Instruction::Match(_, arms, fallback) => {
                    for (_, body) in arms {
                        self.insert(body);
                    }
                    if let Some(body) = fallback {
                        self.insert(body);
                    }
                }
                _ => {}
            }
        }
    }
    let mut branches = Branches {
        types: &function.types,
        global: function_counts(function),
        plans: HashMap::new(),
    };
    visit_block(&function.instructions, &mut branches);
    branches.plans
}

impl Check<'_> {
    fn reject(&mut self, reason: &str) {
        self.error.get_or_insert_with(|| reason.into());
    }
    fn boundary(&mut self, body: &[Instruction]) {
        if self.worker {
            return;
        }
        let escaping = escaping_slots(self.types, self.global, body)
            .into_iter()
            .filter(|slot| !self.replaceable.contains(slot))
            .collect::<Vec<_>>();
        if escaping
            .iter()
            .any(|slot| self.iterator_roots.contains(slot))
        {
            self.reject("cannot prove replacement independent of List iteration; iterate over an independent List value");
        } else if escaping
            .iter()
            .any(|&slot| matches!(self.types[slot], Type::Offset(_)))
        {
            self.reject("offset assignment can escape a loop iteration; keep the reference inside the iteration");
        } else if !escaping.is_empty() {
            self.reject("heap assignment can escape a loop iteration allocation scope");
        }
    }
}
impl Visitor for Check<'_> {
    fn statement(&mut self, s: &Instruction) {
        if loop_statement(s) {
            self.loop_depth += 1;
        }
        match s {
            Instruction::SetField(object, _, value, _) if heap(value.ty) => {
                let independent = super::independent_list(value.ty)
                    && matches!(object.kind, Kind::Variable(slot) if self.field_owners.contains(&slot));
                // Recursive construction creates a distinct receiver per call;
                // this exemption never applies to a shared descendant or loop.
                let fresh = self.fresh_constructor && matches!(object.kind, Kind::Variable(0));
                if !self.worker
                    && !independent
                    && matches!(object.kind, Kind::Variable(slot) if self.iterator_roots.contains(&slot))
                {
                    self.reject("cannot prove replacement independent of List iteration; iterate over an independent List value");
                } else if !self.worker
                    && !independent
                    && (self.loop_depth != 0 || (self.repeated && !fresh) || self.asynchronous)
                {
                    self.reject("shared heap field replacement in repeated or async code has no bounded reclamation proof");
                }
            }
            Instruction::SetIndex(base, _, value, _) if heap(value.ty) => {
                let independent =
                    super::independent_element_base(base, &self.replaceable, &self.field_owners);
                if !self.worker
                    && !independent
                    && (self.loop_depth != 0 || self.repeated || self.asynchronous)
                {
                    self.reject("shared heap List-element replacement in repeated or async code has no bounded reclamation proof");
                }
            }
            Instruction::While(_, body) | Instruction::Until(_, body) => self.boundary(body),
            Instruction::Loop(body)
            | Instruction::For(_, _, _, body, _)
            | Instruction::ForEach(_, _, body) => self.boundary(body),
            Instruction::Break | Instruction::Continue | Instruction::Return
                if self.catching != 0 =>
            {
                self.reject("control transfers out of try bodies are not supported yet");
            }
            _ => {}
        }
    }
    fn leave_statement(&mut self, s: &Instruction) {
        if loop_statement(s) {
            self.loop_depth -= 1;
        }
    }
    fn expression(&mut self, e: &Expression) {
        if matches!(&e.kind, Kind::Call(name, _) if self.constructors.contains(name.as_str())) {
            self.reject("constructors cannot be called directly; construct a fresh instance");
        }
        if matches!(&e.kind, Kind::Call(name, _) if self.removal_hooks.contains(name.as_str())) {
            self.reject("removal hooks cannot be called directly; remove the binding or let its owner finish");
        }

        if let Type::Offset(inner) = e.ty
            && Type::from_id(inner).is_none_or(|ty| heap(ty) || matches!(ty, Type::Offset(_)))
        {
            self.reject("offsets into heap values have no verified lifetime contract yet");
        }
        match &e.kind {
            Kind::Call(name, _)
                if !self.calls.contains(name.as_str())
                    && !native_contract(name, self.calls, self.classes) =>
            {
                self.reject("call has no verified ownership contract")
            }
            Kind::MethodCall(name, _, _) if !self.calls.contains(name.as_str()) => {
                self.reject("method has no verified ownership contract")
            }
            Kind::Collection(..) => {
                self.reject("opaque collection mutations have no verified ownership contract yet")
            }
            Kind::Try(_) => {
                self.catching += 1;
            }
            _ => {}
        }
    }
    fn leave_expression(&mut self, e: &Expression) {
        if matches!(e.kind, Kind::Try(_)) {
            self.catching -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn validate_source(source: &str) -> Result<(), String> {
        let parsed = crate::syntax::parse(source)?;
        let typed = super::super::super::check(&parsed)?;
        validate(&typed, &parsed)
    }
    #[test]
    fn accepts_local_trees_scalar_returns_and_bounded_scopes() {
        validate_source("class C(pub data:List[string]) {} fun work(x:List[int]) r:int { var c=C(data=List[\"a\"]); r=x[0]; } fun main() { for i in 0..10 { var x=List[i]; print.newline(work(x)); } var error=try { var x=List[1]; print.newline(x[2]); }; print.newline(error); }").unwrap();
    }
    #[test]
    fn rejects_all_unproved_escape_and_lifecycle_paths() {
        for (source, reason) in [
            (
                "class Item(pub value:int) {} fun main() { var x=List[Item(value=0)]; for i in 0..2 { x=List[Item(value=i)]; } print.newline(x); }",
                "heap assignment can escape",
            ),
            (
                "class C(pub x:List[int]) {} fun main() { var c=C(x=List[1]); var d=c; for i in 0..2 { c.x=List[i]; } print.newline(d.x); }",
                "heap field replacement",
            ),
            (
                "fun main() { var x=List[1]; var p=x.offset; print.newline(p.by_offset); }",
                "offsets",
            ),
            ("fun main() { loop { var e=try { break; }; } }", "try block"),
        ] {
            let error = validate_source(source).unwrap_err();
            assert!(error.contains(reason), "expected {reason}: {error}");
        }
    }
}

#[cfg(test)]
mod escape_tests {
    use super::*;
    fn checked(source: &str) -> Result<(), String> {
        let parsed = crate::syntax::parse(source)?;
        let typed = super::super::super::check(&parsed)?;
        validate(&typed, &parsed)
    }
    #[test]
    fn borrowed_scalar_references_cross_multiple_calls_and_recursive_branches() {
        checked("fun identity(p:offset[int]) r:offset[int] { r=p; } fun forward(p:offset[int]) r:offset[int] { r=identity(p); } fun choose(a:offset[int], b:offset[int], flag:bool) r:offset[int] { if flag { r=forward(a); return r; } r=forward(b); } fun main() { var x=1; var y=2; var p=choose(x.offset,y.offset,true); x=3; print.newline(p.by_offset); }").unwrap();
        checked("fun left(p:offset[int], n:int) r:offset[int] { if n==0 { r=p; return r; } r=right(p,n-1); } fun right(p:offset[int], n:int) r:offset[int] { r=left(p,n); } fun main() { var x=1; print.newline(right(x.offset,3).by_offset); }").unwrap();
    }
    #[test]
    fn interprocedural_reference_origins_reject_dangling_and_unknown_returns() {
        for source in [
            "fun bad() r:offset[int] { var x=1; r=x.offset; } fun main() { print.newline(bad().by_offset); }",
            "fun bad(x:int) r:offset[int] { r=x.offset; } fun main() { print.newline(bad(1).by_offset); }",
            "fun bad(p:offset[int], flag:bool) r:offset[int] { if flag { r=p; } } fun main() {}",
            "fun identity(p:offset[int]) r:offset[int] { r=p; } fun main(flag:bool) { var x=1; var p=identity(x.offset); if flag { x.remove; } print.newline(p.by_offset); }",
            "fun read(p:offset[int]) r:int { r=p.by_offset; } fun main(flag:bool) { var x=1; var p=x.offset; if flag { x.remove; } print.newline(read(p)); }",
            "fun choose(a:offset[int], b:offset[int], flag:bool) r:offset[int] { if flag { r=a; } else { r=b; } } fun main(flag:bool) { var x=1; var y=2; var p=choose(x.offset,y.offset,flag); x.remove; print.newline(p.by_offset); }",
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains("reference"), "{source}: {error}");
        }
    }
    #[test]
    fn recursive_shared_replacement_requires_a_bounded_reclamation_proof() {
        checked("class Node(pub &next:Node,pub id:int) { fun __new__() { if self.id==0 { self.next=Node(next=self,id=1); } } } fun main() { var node=Node(next=None,id=0); }").unwrap();
        for source in [
            "class Item(pub value:string) {} class C(pub data:List[Item]) {} fun update(c:C,n:int) r:None { c.data=List[Item(value=\"new\")]; if n>0 { update(c,n-1); } } fun main() { var c=C(data=List[Item(value=\"old\")]); update(c,4); }",
            "class Item(pub value:string) {} class C(pub data:List[Item]) {} fun write(c:C) r:None { c.data=List[Item(value=\"new\")]; } fun left(c:C,n:int) r:None { write(c); if n>0 { right(c,n-1); } } fun right(c:C,n:int) r:None { left(c,n); } fun main() { var c=C(data=List[Item(value=\"old\")]); left(c,4); }",
            "class Item(pub value:string) {} fun update(items:List[List[Item]],n:int) r:None { items[0]=List[Item(value=\"new\")]; if n>0 { update(items,n-1); } } fun main() { var items=List[List[Item(value=\"old\")]]; update(items,4); }",
            "class Item(pub value:string) {} class Target(pub values:List[Item]) {} class Builder(pub &target:Target,pub n:int) { fun __new__() { self.target.values=List[Item(value=\"new\")]; if self.n>0 { var child=Builder(target=self.target,n=self.n-1); } } } fun main() { var target=Target(values=List[Item(value=\"old\")]); var builder=Builder(target=target,n=4); }",
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains("bounded reclamation proof"), "{error}");
        }
    }
    #[test]
    fn mutable_scalar_list_parameters_have_independent_replacement_storage() {
        checked("fun update(items:List[List[int]]) r:int { for i in 0..100 { items[0]=List[i]; } r=items[0][0]; } fun main() { var items=List[List[1]]; for i in 0..10 { print.newline(update(items)); } print.newline(items); }").unwrap();
        // Rebinding alone still permits a read-only loan of the caller's array.
        let parsed = crate::syntax::parse("fun rebind(items:List[int]) r:int { for i in 0..10 { items=List[i]; } r=items[0]; } fun main() { var items=List[1]; print.newline(rebind(items)); print.newline(items); }").unwrap();
        let typed = super::super::super::check(&parsed).unwrap();
        let rebind = typed.functions.iter().find(|f| f.name == "rebind").unwrap();
        assert!(!super::super::replaceable_lists(rebind).contains(&0));
        assert!(validate(&typed, &parsed).is_err());
    }
    #[test]
    fn class_results_require_initialization_on_every_normal_return() {
        for source in [
            "class C(pub n:int) {} fun bad() r:C {} fun main() {}",
            "class C(pub n:int) {} fun bad(flag:bool) r:C { if flag { r=C(n=1); } } fun main() {}",
            "class C(pub n:int) {} fun bad() r:C { print.newline(r.n); r=C(n=1); } fun main() {}",
        ] {
            let error = checked(source).unwrap_err();
            assert!(
                error.contains("before initialization") || error.contains("not initialized"),
                "{source}: {error}"
            );
        }
        checked("class C(pub n:int) {} fun good(flag:bool) r:C { if flag { r=C(n=1); return r; } r=C(n=2); } fun main() { print.newline(good(true)); }").unwrap();
    }
    #[test]
    fn nested_try_promotes_outer_heap_slots_but_not_local_temporaries() {
        let source = "fun main() { var x=List[1]; var error=try { var inner=try { x=List[2]; }; var local=List[3]; print.newline(local); }; print.newline(x); }";
        let parsed = crate::syntax::parse(source).unwrap();
        let typed = super::super::super::check(&parsed).unwrap();
        validate(&typed, &parsed).unwrap();
        let function = typed.functions.iter().find(|f| f.name == "main").unwrap();
        let promotions = try_promotions(function);
        assert_eq!(promotions.len(), 2);
        assert!(promotions.values().all(|slots| slots.len() == 1));
        let mut slots = promotions.values();
        assert_eq!(slots.next(), slots.next());
    }
    #[test]
    fn scalar_offsets_stay_local_and_reject_unverified_lifetimes() {
        assert!(contains_offset(Type::Optional(
            Type::Offset(Type::Bool.id()).id()
        )));
        assert!(!contains_offset(Type::Optional(Type::Bool.id())));
        checked("fun main(flag:bool) { var x=1; var y=2; var p=x.offset; if flag { p=y.offset; } print.newline(p.by_offset); }").unwrap();
        for (source, reason) in [
            (
                "fun main() { var x=1; var p=x.offset; var e=try {}; print.newline(p.by_offset); }",
                "exceptional control flow",
            ),
            (
                "fun main() { var x=1; var p=x.offset; for i in 0..2 { var y=i; p=y.offset; } print.newline(p.by_offset); }",
                "offset assignment can escape",
            ),
            (
                "fun main(flag:bool) { var x=1; var y=2; var p=y.offset; if flag { p=x.offset; } else { p=y.offset; } x.remove; print.newline(p.by_offset); }",
                "another control-flow path",
            ),
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }
    #[test]
    fn replacement_requires_complete_independence() {
        checked("class C(pub data:List[int]) {} fun main() { var c=C(data=List[1]); for i in 0..10 { c.data=List[i]; } print.newline(c.data); }").unwrap();
        checked("fun main() { var x=List[List[1]]; for i in 0..10 { x=List[List[i]]; } print.newline(x); }").unwrap();
        for (source, reason) in [
            (
                "fun main() { var x=List[1]; var held=x:Optional[List[int]]; for i in 0..2 { x=List[i]; } print.newline(held); }",
                "heap assignment can escape",
            ),
            (
                "class C(pub data:List[int]) {} fun main() { var c=C(data=List[1]); var alias=c:Optional[C]; for i in 0..2 { c.data=List[i]; } print.newline(alias); }",
                "heap field replacement",
            ),
            (
                "class C(pub data:List[int]) {} fun mutate(c:C) r:int { for i in 0..2 { c.data=List[i]; } r=0; } fun main() {}",
                "heap field replacement",
            ),
            (
                "use std/async; class C(pub n:int) { fun __remove__() { async.yield(); } } fun main() { var c=C(n=1); }",
                "cleanup cannot suspend",
            ),
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains(reason), "{source}: {error}");
        }
    }
    #[test]
    fn rejects_direct_hook_calls_and_repeated_shared_writes_through_methods() {
        checked("class C(pub n:int) { fun __remove__() {} pub fun invoke() r:None { self.__remove__(); } } fun main() { var c=C(n=1); c.invoke(); }").unwrap();
        let error = checked("class C(pub n:int) { fun __remove__() {} pub fun invoke() r:None { C____remove__(self); } } fun main() { var c=C(n=1); c.invoke(); }").unwrap_err();
        assert!(
            error.contains("removal hooks cannot be called directly"),
            "{error}"
        );
        let error = checked("class C(pub value:string) { pub fun replace() r:None { self.value=\"new\"; } } fun main() { var c=C(value=\"old\"); for i in 0..10 { c.replace(); } }").unwrap_err();
        assert!(error.contains("bounded reclamation proof"), "{error}");
        checked("class C(pub value:string) { pub fun replace() r:None { self.value=\"new\"; } } fun main() { var c=C(value=\"old\"); c.replace(); print.newline(c.value); }").unwrap();
    }
    #[test]
    fn heap_list_stores_require_independent_repeated_storage() {
        checked("fun main() { var x=List[List[1]]; for i in 0..10 { x[0]=List[i]; } }").unwrap();
        checked(
            "fun main() { var x=List[\"old\"]; var old=x[0]; x[0]=\"new\"; print.newline(old); }",
        )
        .unwrap();
        for source in [
            "class Item(pub value:int) {} fun main() { var x=List[Item(value=0)]; for i in 0..10 { x[0]=Item(value=i); } }",
            "fun main() { var x=List[List[1]]; var held=x:Optional[List[List[int]]]; for i in 0..10 { x[0]=List[i]; } print.newline(held); }",
            "fun main() { var x=List[List[1]]; for row in x[0] { x[0]=List[row]; } }",
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains("bounded reclamation proof"), "{error}");
        }
    }

    #[test]
    fn iterator_storage_is_not_reclaimed_by_loop_replacement() {
        for source in [
            "fun main() { var x=List[1,2]; for item in x { x=List[item]; } print.newline(x); }",
            "class C(pub data:List[int]) {} fun main() { var c=C(data=List[1,2]); for item in c.data { c.data=List[item]; } }",
        ] {
            let error = checked(source).unwrap_err();
            assert!(error.contains("independent of List iteration"), "{error}");
        }
        checked("fun main() { var x=List[1,2]; var snapshot=x; for item in snapshot { x=List[item]; } print.newline(x); }").unwrap();
        checked("class C(pub data:List[int]) {} fun main() { var c=C(data=List[1,2]); var snapshot=c.data; for item in snapshot { c.data=List[item]; } print.newline(c.data); }").unwrap();
    }
    #[test]
    fn async_handle_payload_cycles_cannot_bypass_owned_reclamation() {
        let error =
            checked("use std/async; class Payload(pub channel:Channel[Payload]) {} fun main() {}")
                .unwrap_err();
        assert!(error.contains("retain its own payload graph"), "{error}");
        checked("use std/async; class Payload(pub channel:Channel[int]) {} fun main() {}").unwrap();
        // Native class cycles without opaque handles keep their existing region contract.
        checked("class Node(pub &next:Node) {} fun main() { var x=Node(next=None); }").unwrap();
    }

    #[test]
    fn opaque_contracts_are_explicit_and_fail_closed() {
        let functions = HashSet::from(["worker"]);
        assert!(native_contract("$input", &functions, 1));
        assert!(native_contract("$async.create.worker", &functions, 1));
        assert!(native_contract("$async.spawn_class.0", &functions, 1));
        assert!(!native_contract("$async.spawn_class.1", &functions, 1));
        assert!(!native_contract("$async.create.unknown", &functions, 1));
        assert!(!native_contract("$async.unknown", &functions, 1));
        assert!(!native_contract("external", &functions, 1));
    }
}
