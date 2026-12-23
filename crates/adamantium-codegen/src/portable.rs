//! C11 lowering of the complete typed IR. The C toolchain owns instruction
//! selection and the platform ABI; language values keep the runtime's two words.
use adamantium_ir::typed::{self, ArithmeticOperator, ComparisonOperator, LogicalOperator};
use adamantium_types::{Type, Value};
use std::{collections::HashMap, fmt::Write};

type Program = typed::Program<Type, Value>;
type Function = typed::Function<Type, Value>;
type Expression = typed::Expression<Type, Value>;
type Kind = typed::ExpressionKind<Type, Value>;
type Statement = typed::Statement<Type, Value>;

// C's && guards every indirect optional payload read.
fn value_test(test: typed::ValueTest, ty: Type, value: String) -> String {
    match ty {
        Type::None => "0".into(),
        Type::Bool if test == typed::ValueTest::Truthy => format!("({value}.lo!=0)"),
        Type::Optional(inner) => {
            if test == typed::ValueTest::Present {
                return format!("({value}.hi!=0)");
            }
            let inner = Type::from_id(inner).expect("checked optional type");
            let payload = if inner.wide_optional_value() {
                format!("(*fields({value}))")
            } else {
                value.clone()
            };
            format!("({value}.hi!=0 && {})", value_test(test, inner, payload))
        }
        _ => "1".into(),
    }
}

// Clang/GCC target-defined types keep object emission independent of libc
// headers and SDKs, including when compiling for a different OS or ABI.
const HEADER: &str = r#"typedef __UINT64_TYPE__ uint64_t;
typedef __UINT32_TYPE__ uint32_t;
typedef __INT32_TYPE__ int32_t;
typedef __UINTPTR_TYPE__ uintptr_t;
typedef __SIZE_TYPE__ size_t;
/* ULL covers every 64-bit bit pattern without compiler-specific constant macros. */
#define UINT64_C(value) value##ULL
extern void *memset(void*,int,size_t);
typedef struct { uint64_t lo, hi; } V;
typedef struct { V a,b,c,output; uint32_t operation,ty,from,line; } Request;
typedef struct { const unsigned char *name; size_t length; uint32_t ty,optional; } Spec;
typedef struct { V wasm,command,arguments[8]; uint32_t types[8],count,result_type,filesystem,reserved; V output; } Package;
_Static_assert(sizeof(void*) == 8, "Adamantium currently requires 64-bit pointers");
_Static_assert(sizeof(V) == 16, "runtime Value ABI");
_Static_assert(sizeof(Request) == 80, "runtime Request ABI");
_Static_assert(sizeof(Spec) == 24, "runtime ArgumentSpec ABI");
_Static_assert(sizeof(Package) == 224, "runtime PackageCall ABI");
extern uint32_t ad_evaluate(Request*);
extern uint32_t ad_input(const V*,V*);
extern uint32_t ad_print(const V*,uint32_t,uint32_t);
extern void ad_message(const V*,size_t,uint32_t);
extern V *ad_object_new(size_t);
extern V *ad_object_clone(const V*,size_t);
extern uint32_t ad_list_error(size_t,size_t,size_t);
extern uint32_t ad_optional_error(size_t);
extern uint32_t ad_parse_arguments(size_t,const char*const*,const Spec*,size_t,V*);
extern uint32_t ad_package_call(Package*);
extern void ad_try_begin(void);
extern void ad_try_end(V*);
extern uint32_t ad_has_error(void);
extern uint32_t ad_is_trying(void);
extern void ad_gc_enter(const V*,size_t);
extern void ad_gc_leave(void);
extern void ad_gc_collect(void);
_Noreturn extern void ad_exit(int32_t);
static V *fields(V value) { return (V*)(uintptr_t)value.lo; }
"#;

/// Lower a checked program without passing through an architecture-specific IR.
/// Function names are mapped to numeric symbols, so source identifiers cannot
/// escape into generated C. All string literals are emitted as byte arrays.
pub fn emit(program: &Program, entry: &str) -> Result<String, String> {
    emit_with_packages(program, entry, &HashMap::new())
}

/// Embed supplied WASM assets so generated objects do not depend on host paths.
/// Missing assets retain the path-based runtime ABI for standalone IR consumers.
pub fn emit_with_packages(
    program: &Program,
    entry: &str,
    assets: &HashMap<String, Vec<u8>>,
) -> Result<String, String> {
    let entry = program
        .functions
        .iter()
        .position(|f| f.name == entry)
        .ok_or_else(|| format!("missing entry function '{entry}'"))?;
    let mut generator = Generator {
        program,
        assets,
        text: String::new(),
        strings: Vec::new(),
        async_image: None,
        next: 0,
        max_slot: 0,
        next_symbol: 0,
        loops: Vec::new(),
        errors: vec!["failed".into()],
        types: Vec::new(),
    };
    let mut functions = String::new();
    for (index, function) in program.functions.iter().enumerate() {
        generator.next = function.types.len();
        generator.max_slot = generator.next;
        generator.types.clone_from(&function.types);
        generator.text.clear();
        for slot in 0..function.parameters {
            generator.line(format!("s[{slot}] = args[{slot}];"));
        }
        generator.statements(&function.instructions, function)?;
        let count = generator.max_slot.max(1);
        writeln!(functions, "static V f{index}(const V *args) {{\n V s[{count}] = {{0}};\n ad_gc_enter(s,{count});\n{}\n goto returned;\nfailed:;\n if (!ad_is_trying()) ad_exit(2);\nreturned:;\n ad_gc_leave();\n return {};\n}}", generator.text,
            function.result.map_or("(V){0}".into(), |s| format!("s[{s}]"))).unwrap();
    }
    let main = &program.functions[entry];
    let mut text = HEADER.to_owned();
    for index in 0..program.functions.len() {
        writeln!(text, "static V f{index}(const V*);").unwrap();
    }
    let mut specs = Vec::new();
    for (name, ty) in main
        .parameter_names
        .iter()
        .zip(&main.types[..main.parameters])
    {
        let value = generator.string(name.as_bytes());
        specs.push(format!(
            "{{(const unsigned char*)(uintptr_t)({value}).lo,{}, {},{}}}",
            name.len(),
            ty.id(),
            u8::from(matches!(ty, Type::Optional(_)))
        ));
    }
    for (index, bytes) in generator.strings.iter().enumerate() {
        writeln!(
            text,
            "static const unsigned char str{index}[] = {{{}}};",
            bytes
                .iter()
                .chain(std::iter::once(&0))
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
        .unwrap();
    }
    text.push_str(&functions);
    // Specs are initialized at entry, where pointer-to-integer conversions are
    // valid C expressions rather than implementation-specific static constants.
    writeln!(text, "int main(int argc, char **argv) {{\n Spec specs[{}] = {{{}}};\n V args[{}] = {{0}};\n if(ad_parse_arguments((size_t)argc,(const char*const*)argv,specs,{},args)) ad_exit(2);\n f{entry}(args);\n ad_exit(0);\n}}", main.parameters.max(1), if specs.is_empty() { "{0}".into() } else { specs.join(",") }, main.parameters.max(1), main.parameters).unwrap();
    Ok(text)
}

struct Generator<'a> {
    program: &'a Program,
    assets: &'a HashMap<String, Vec<u8>>,
    text: String,
    strings: Vec<Vec<u8>>,
    async_image: Option<String>,
    next: usize,
    max_slot: usize,
    next_symbol: usize,
    loops: Vec<(String, String)>,
    errors: Vec<String>,
    types: Vec<Type>,
}

impl Generator<'_> {
    fn line(&mut self, text: impl AsRef<str>) {
        writeln!(self.text, " {}", text.as_ref()).unwrap();
    }
    fn symbol(&mut self) -> usize {
        let n = self.next_symbol;
        self.next_symbol += 1;
        n
    }
    fn label(&mut self) -> String {
        format!("l{}", self.symbol())
    }
    fn save(&mut self, value: impl AsRef<str>) -> usize {
        let n = self.next;
        self.next += 1;
        self.max_slot = self.max_slot.max(self.next);
        self.line(format!("s[{n}] = {};", value.as_ref()));
        n
    }
    fn error(&self) -> &str {
        self.errors.last().expect("function error target")
    }
    fn check(&mut self, call: impl AsRef<str>) {
        self.line(format!("if ({}) goto {};", call.as_ref(), self.error()));
    }
    fn string(&mut self, bytes: &[u8]) -> String {
        let n = self
            .strings
            .iter()
            .position(|existing| existing == bytes)
            .unwrap_or_else(|| {
                let index = self.strings.len();
                self.strings.push(bytes.to_vec());
                index
            });
        format!("(V){{(uint64_t)(uintptr_t)str{n}, {}}}", bytes.len())
    }
    fn evaluate(
        &mut self,
        op: u32,
        ty: Type,
        from: Type,
        operands: &[usize],
        line: usize,
    ) -> usize {
        let mut values = ["{0}".to_owned(), "{0}".to_owned(), "{0}".to_owned()];
        for (i, s) in operands.iter().enumerate() {
            values[i] = format!("s[{s}]");
        }
        let n = self.symbol();
        self.line(format!(
            "Request r{n} = {{{},{},{},{{0}},{op},{},{},{line}}};",
            values[0],
            values[1],
            values[2],
            ty.id(),
            from.id()
        ));
        self.check(format!("ad_evaluate(&r{n})"));
        self.save(format!("r{n}.output"))
    }
    fn call(&mut self, name: &str, slots: &[usize]) -> Result<usize, String> {
        let n = self.symbol();
        let values = slots
            .iter()
            .map(|s| format!("s[{s}]"))
            .collect::<Vec<_>>()
            .join(",");
        self.line(format!(
            "V a{n}[{}] = {{{}}};",
            slots.len().max(1),
            if slots.is_empty() { "{0}" } else { &values }
        ));
        let index = self
            .program
            .functions
            .iter()
            .position(|f| f.name == name)
            .ok_or_else(|| format!("missing function '{name}'"))?;
        let result = self.save(format!("f{index}(a{n})"));
        self.check("ad_has_error()");
        Ok(result)
    }
    fn expression_call(
        &mut self,
        name: &str,
        arguments: &[Expression],
        receiver: Option<usize>,
    ) -> Result<usize, String> {
        if name.starts_with("$async.") {
            let mut slots = Vec::new();
            for argument in arguments {
                slots.push(self.expression(argument)?);
            }
            let id = self.symbol();
            let values = slots
                .iter()
                .map(|slot| format!("s[{slot}]"))
                .collect::<Vec<_>>()
                .join(",");
            self.line(format!(
                "V async_args{id}[{}] = {{{}}};",
                slots.len().max(1),
                if values.is_empty() { "{0}" } else { &values }
            ));
            let array = self.save(format!("(V){{(uintptr_t)async_args{id},{}}}", slots.len()));
            let image = if let Some(image) = &self.async_image {
                image.clone()
            } else {
                let bytes = self.program.async_image();
                let image = self.string(&bytes);
                self.async_image = Some(image.clone());
                image
            };
            let program = self.save(image);
            let operation = self.string(name.as_bytes());
            let operation = self.save(operation);
            return Ok(self.evaluate(
                1000,
                Type::None,
                Type::None,
                &[program, operation, array],
                0,
            ));
        }
        if let Some((op, ty)) = adamantium_types::random::decode(name) {
            let mut slots = Vec::new();
            for arg in arguments {
                slots.push(self.expression(arg)?);
            }
            return Ok(self.evaluate(op, ty, arguments.first().map_or(ty, |a| a.ty), &slots, 0));
        }
        if name == "$input" {
            let prompt = self.expression(&arguments[0])?;
            let output = self.save("(V){0,0}");
            self.check(format!("ad_input(&s[{prompt}],&s[{output}])"));
            return Ok(output);
        }
        let mut slots = receiver.into_iter().collect::<Vec<_>>();
        for argument in arguments {
            let slot = self.expression(argument)?;
            slots.push(self.clone_value(slot, argument.ty));
        }
        if let Some(package) = self.program.package_functions.get(name) {
            let n = self.symbol();
            let asset = self.assets.get(&package.wasm_path);
            let embedded = u8::from(asset.is_some());
            let path = self.string(asset.map_or(package.wasm_path.as_bytes(), Vec::as_slice));
            let command = self.string(package.command.as_bytes());
            self.line(format!("Package p{n} = {{0}}; p{n}.wasm={path}; p{n}.command={command}; p{n}.count={}; p{n}.result_type={}; p{n}.filesystem={}; p{n}.reserved={embedded};",slots.len(),package.result.id(),package.filesystem));
            for (i, (s, arg)) in slots.iter().zip(arguments).enumerate() {
                self.line(format!(
                    "p{n}.arguments[{i}]=s[{s}]; p{n}.types[{i}]={};",
                    arg.ty.id()
                ));
            }
            self.check(format!("ad_package_call(&p{n})"));
            Ok(self.save(format!("p{n}.output")))
        } else {
            self.call(name, &slots)
        }
    }
    fn clone_value(&mut self, source: usize, ty: Type) -> usize {
        match ty {
            Type::Class(id)
                if adamantium_types::collections::collection_types(
                    &self.program.classes[id as usize].name,
                    self.program.classes[id as usize]
                        .fields
                        .iter()
                        .map(|f| f.ty),
                )
                .is_some() =>
            {
                let (key, value) = adamantium_types::collections::collection_types(
                    &self.program.classes[id as usize].name,
                    self.program.classes[id as usize]
                        .fields
                        .iter()
                        .map(|f| f.ty),
                )
                .expect("checked collection layout");
                self.evaluate(
                    adamantium_types::collections::CollectionOperation::Clone as u32,
                    key,
                    value,
                    &[source],
                    0,
                )
            }
            Type::Class(id) => self.save(format!(
                "(V){{(uint64_t)(uintptr_t)ad_object_clone(fields(s[{source}]),{}),0}}",
                self.program.class_sizes[id as usize]
            )),
            Type::List(inner) => {
                let copy=self.save(format!("(V){{(uint64_t)(uintptr_t)ad_object_clone(fields(s[{source}]),s[{source}].hi),s[{source}].hi}}"));
                let inner = Type::from_id(inner).expect("checked list type");
                if matches!(inner, Type::Class(_) | Type::List(_)) {
                    let n = self.symbol();
                    self.line(format!("for(size_t i{n}=0;i{n}<s[{copy}].hi;++i{n}) {{"));
                    let element = self.save(format!("fields(s[{copy}])[i{n}]"));
                    let cloned = self.clone_value(element, inner);
                    self.line(format!("fields(s[{copy}])[i{n}]=s[{cloned}]; }}"));
                }
                copy
            }
            _ => source,
        }
    }
    fn bounds(&mut self, list: usize, index: usize, line: usize) {
        self.line(format!("if(s[{index}].lo>=s[{list}].hi) {{ ad_list_error(s[{index}].lo,s[{list}].hi,{line}); goto {}; }}",self.error()));
    }
    fn expression(&mut self, expr: &Expression) -> Result<usize, String> {
        Ok(match &expr.kind {
            Kind::Constant(v) => self.save(format!("(V){{UINT64_C({}),UINT64_C({})}}", v.lo, v.hi)),
            Kind::String(bytes) => {
                let v = self.string(bytes);
                self.save(v)
            }
            Kind::Variable(s) => self.save(format!("s[{s}]")),
            Kind::Test(test, value) => {
                let slot = self.expression(value)?;
                let condition = value_test(*test, value.ty, format!("s[{slot}]"));
                self.save(format!("(V){{{condition},0}}"))
            }
            Kind::Address(s) => self.save(format!("(V){{(uint64_t)(uintptr_t)&s[{s}],0}}")),
            Kind::Dereference(v) => {
                let s = self.expression(v)?;
                self.save(format!("*fields(s[{s}])"))
            }
            Kind::Call(name, args) => self.expression_call(name, args, None)?,
            Kind::Collection(op, key, value, arguments, line) => {
                let mut slots = Vec::new();
                for argument in arguments {
                    slots.push(self.expression(argument)?);
                }
                self.evaluate(*op as u32, *key, *value, &slots, *line)
            }
            Kind::MethodCall(name, object, args) => {
                let s = self.expression(object)?;
                self.expression_call(name, args, Some(s))?
            }
            Kind::Field(object, i) => {
                let s = self.expression(object)?;
                self.save(format!("fields(s[{s}])[{i}]"))
            }
            Kind::Construct(_, values, constructor) => {
                let mut slots = Vec::new();
                for value in values {
                    let s = self.expression(value)?;
                    slots.push(self.clone_value(s, value.ty));
                }
                let object = self.save(format!(
                    "(V){{(uint64_t)(uintptr_t)ad_object_new({}),0}}",
                    values.len()
                ));
                for (i, s) in slots.iter().enumerate() {
                    self.line(format!("fields(s[{object}])[{i}]=s[{s}];"));
                }
                if let Some(constructor) = constructor {
                    self.call(constructor, &[object])?;
                }
                object
            }
            Kind::List(values) => {
                let mut slots = Vec::new();
                for v in values {
                    let s = self.expression(v)?;
                    slots.push(self.clone_value(s, v.ty));
                }
                let list = self.save(format!(
                    "(V){{(uint64_t)(uintptr_t)ad_object_new({}),{}}}",
                    values.len(),
                    values.len()
                ));
                for (i, s) in slots.iter().enumerate() {
                    self.line(format!("fields(s[{list}])[{i}]=s[{s}];"));
                }
                list
            }
            Kind::Negate(v) | Kind::Convert(v) => {
                let s = self.expression(v)?;
                self.evaluate(
                    if matches!(expr.kind, Kind::Negate(_)) {
                        4
                    } else {
                        5
                    },
                    expr.ty,
                    v.ty,
                    &[s],
                    0,
                )
            }
            Kind::Not(v) => {
                let s = self.expression(v)?;
                self.save(format!("(V){{!s[{s}].lo,0}}"))
            }
            Kind::Logical(op, left, right) => {
                let a = self.expression(left)?;
                let result = self.save(format!(
                    "(V){{{},0}}",
                    u8::from(matches!(op, LogicalOperator::Or))
                ));
                self.line(format!(
                    "if({}s[{a}].lo) {{",
                    if matches!(op, LogicalOperator::Or) {
                        "!"
                    } else {
                        ""
                    }
                ));
                let b = self.expression(right)?;
                self.line(format!("s[{result}]=s[{b}]; }}"));
                result
            }
            Kind::Binary(op, a, b) => {
                let a = self.expression(a)?;
                let b = self.expression(b)?;
                self.evaluate(
                    match op {
                        ArithmeticOperator::Add => 0,
                        ArithmeticOperator::Subtract => 1,
                        ArithmeticOperator::Multiply => 2,
                        ArithmeticOperator::Divide => 3,
                        ArithmeticOperator::Remainder => 13,
                    },
                    expr.ty,
                    expr.ty,
                    &[a, b],
                    0,
                )
            }
            Kind::Compare(op, a, b) => {
                let ty = a.ty;
                let a = self.expression(a)?;
                let b = self.expression(b)?;
                self.evaluate(
                    match op {
                        ComparisonOperator::Equal => 7,
                        ComparisonOperator::NotEqual => 8,
                        ComparisonOperator::Less => 9,
                        ComparisonOperator::LessEqual => 10,
                        ComparisonOperator::Greater => 11,
                        ComparisonOperator::GreaterEqual => 12,
                    },
                    ty,
                    ty,
                    &[a, b],
                    0,
                )
            }
            Kind::StringLength(v, line) => {
                let s = self.expression(v)?;
                self.evaluate(14, Type::U64, Type::String, &[s], *line)
            }
            Kind::Index(list, index, line) => {
                let string = list.ty == Type::String;
                let list = self.expression(list)?;
                let index = self.expression(index)?;
                if string {
                    self.evaluate(15, Type::String, Type::String, &[list, index], *line)
                } else {
                    self.bounds(list, index, *line);
                    self.save(format!("fields(s[{list}])[s[{index}].lo]"))
                }
            }
            Kind::Unwrap(v, line) => {
                let s = self.expression(v)?;
                self.line(format!(
                    "if(!s[{s}].hi) {{ ad_optional_error({line}); goto {}; }}",
                    self.error()
                ));
                self.save(format!("s[{s}].hi==2 ? *fields(s[{s}]) : s[{s}]"))
            }
            Kind::Try(body) => {
                let failed = self.label();
                let done = self.label();
                let result = self.save("(V){0}");
                self.line("ad_try_begin();");
                self.errors.push(failed.clone());
                // A try body cannot return a value through the enclosing function.
                let context = Function {
                    name: String::new(),
                    parameters: 0,
                    result: None,
                    types: self.types.clone(),
                    instructions: Vec::new(),
                    parameter_names: Vec::new(),
                };
                self.statements(body, &context)?;
                self.errors.pop();
                self.line(format!(
                    "goto {done}; {failed}:; {done}:; ad_try_end(&s[{result}]);"
                ));
                result
            }
        })
    }
    fn print(&mut self, slot: usize, ty: Type, newline: bool) {
        self.check(format!(
            "ad_print(&s[{slot}],{},{})",
            ty.id(),
            u8::from(newline)
        ));
    }
    fn text(&mut self, text: &str, newline: bool) {
        let v = self.string(text.as_bytes());
        let s = self.save(v);
        self.print(s, Type::String, newline);
    }
    fn statements(&mut self, body: &[Statement], function: &Function) -> Result<(), String> {
        for statement in body {
            let mark = self.next;
            self.line("{");
            match statement {
                Statement::Noop => (),
                Statement::Assign(slot, v) => {
                    let s = self.expression(v)?;
                    let s = self.clone_value(s, v.ty);
                    self.line(format!("s[{slot}]=s[{s}];"));
                }
                Statement::Disconnect(dst, src) => self.line(format!("s[{dst}]=s[{src}];")),
                Statement::Remove(object, hook) => {
                    if let Some(hook) = hook {
                        let s = self.expression(object)?;
                        self.call(hook, &[s])?;
                    }
                }
                Statement::Clamp(slot, lo, hi) => {
                    let a = self.expression(lo)?;
                    let b = self.expression(hi)?;
                    let ty = function.types[*slot];
                    let r = self.evaluate(6, ty, ty, &[*slot, a, b], 0);
                    self.line(format!("s[{slot}]=s[{r}];"));
                }
                Statement::Call(expr) => {
                    self.expression(expr)?;
                }
                Statement::Print(v, newline) => {
                    let s = self.expression(v)?;
                    if let Type::Class(id) = v.ty {
                        let class = &self.program.classes[id as usize];
                        self.text(&format!("{}(", class.name), false);
                        let mut first = true;
                        for (i, field) in class.fields.iter().enumerate() {
                            if !field.public {
                                continue;
                            }
                            if !first {
                                self.text(", ", false);
                            }
                            first = false;
                            self.text(&format!("{}=", field.name), false);
                            let field_slot = self.save(format!("fields(s[{s}])[{i}]"));
                            self.print(field_slot, field.ty, false);
                        }
                        self.text(")", *newline);
                    } else {
                        self.print(s, v.ty, *newline);
                    }
                }
                Statement::Message(v, panic, line) => {
                    let s = self.expression(v)?;
                    self.line(format!("ad_message(&s[{s}],{line},{});", u8::from(*panic)));
                    if *panic {
                        self.line(format!("goto {};", self.error()));
                    }
                }
                Statement::Exit(v) => {
                    let code = if let Some(v) = v {
                        let s = self.expression(v)?;
                        format!("(int32_t)s[{s}].lo")
                    } else {
                        "0".into()
                    };
                    self.line(format!("ad_exit({code});"));
                }
                Statement::Return => self.line("goto returned;"),
                Statement::SetField(object, i, value, hook) => {
                    let object = self.expression(object)?;
                    let s = self.expression(value)?;
                    let s = self.clone_value(s, value.ty);
                    self.line(format!("fields(s[{object}])[{i}]=s[{s}];"));
                    if let Some(hook) = hook {
                        self.call(hook, &[object])?;
                    }
                }
                Statement::SetIndex(list, index, value, line) => {
                    let list = self.expression(list)?;
                    let index = self.expression(index)?;
                    let s = self.expression(value)?;
                    let s = self.clone_value(s, value.ty);
                    self.bounds(list, index, *line);
                    self.line(format!("fields(s[{list}])[s[{index}].lo]=s[{s}];"));
                }
                Statement::If(condition, yes, no) => {
                    let s = self.expression(condition)?;
                    self.line(format!("if(s[{s}].lo) {{"));
                    self.statements(yes, function)?;
                    self.line("} else {");
                    self.statements(no, function)?;
                    self.line("}");
                }
                Statement::While(condition, body) | Statement::Until(condition, body) => {
                    let start = self.label();
                    let end = self.label();
                    self.loops.push((start.clone(), end.clone()));
                    self.line(format!("{start}:; ad_gc_collect();"));
                    let s = self.expression(condition)?;
                    self.line(format!(
                        "if({}s[{s}].lo) goto {end};",
                        if matches!(statement, Statement::While(..)) {
                            "!"
                        } else {
                            ""
                        }
                    ));
                    self.statements(body, function)?;
                    self.line(format!("goto {start}; {end}:;"));
                    self.loops.pop();
                }
                Statement::Loop(body) => {
                    let start = self.label();
                    let end = self.label();
                    self.loops.push((start.clone(), end.clone()));
                    self.line(format!("{start}:; ad_gc_collect();"));
                    self.statements(body, function)?;
                    self.line(format!("goto {start}; {end}:;"));
                    self.loops.pop();
                }
                Statement::For(slot, start, end, body, endpoint) => {
                    let initial = self.expression(start)?;
                    self.line(format!("s[{slot}]=s[{initial}];"));
                    let limit = self.expression(end)?;
                    let condition = self.label();
                    let increment = self.label();
                    let done = self.label();
                    self.loops.push((increment.clone(), done.clone()));
                    self.line(format!("{condition}:; ad_gc_collect();"));
                    let inclusive = *endpoint == adamantium_ir::typed::RangeEnd::Inclusive;
                    let r = self.evaluate(
                        if inclusive { 10 } else { 9 },
                        start.ty,
                        start.ty,
                        &[*slot, limit],
                        0,
                    );
                    self.line(format!("if(!s[{r}].lo) goto {done};"));
                    self.statements(body, function)?;
                    self.line(format!("{increment}:;"));
                    if inclusive {
                        let r = self.evaluate(12, start.ty, start.ty, &[*slot, limit], 0);
                        self.line(format!("if(s[{r}].lo) goto {done};"));
                    }
                    let one = self.save("(V){1,0}");
                    let r = self.evaluate(0, start.ty, start.ty, &[*slot, one], 0);
                    self.line(format!("s[{slot}]=s[{r}]; goto {condition}; {done}:;"));
                    self.loops.pop();
                }
                Statement::ForEach(slot, collection, body) => {
                    let Type::List(inner) = collection.ty else {
                        return Err("for-each requires List".into());
                    };
                    let list = self.expression(collection)?;
                    let index = self.save("(V){0}");
                    let condition = self.label();
                    let increment = self.label();
                    let done = self.label();
                    self.loops.push((increment.clone(), done.clone()));
                    self.line(format!("{condition}:; ad_gc_collect(); if(s[{index}].lo>=s[{list}].hi) goto {done};"));
                    let s = self.save(format!("fields(s[{list}])[s[{index}].lo]"));
                    let s = self.clone_value(s, Type::from_id(inner).expect("checked list type"));
                    self.line(format!("s[{slot}]=s[{s}];"));
                    self.statements(body, function)?;
                    self.line(format!(
                        "{increment}:; ++s[{index}].lo; goto {condition}; {done}:;"
                    ));
                    self.loops.pop();
                }
                Statement::Match(value, arms, fallback) => {
                    let s = self.expression(value)?;
                    let done = self.label();
                    for (pattern, body) in arms {
                        let next = self.label();
                        let p = self.expression(pattern)?;
                        let r = self.evaluate(7, value.ty, value.ty, &[s, p], 0);
                        self.line(format!("if(!s[{r}].lo) goto {next};"));
                        self.statements(body, function)?;
                        self.line(format!("goto {done}; {next}:;"));
                    }
                    if let Some(body) = fallback {
                        self.statements(body, function)?;
                    }
                    self.line(format!("{done}:;"));
                }
                Statement::Break | Statement::Continue => {
                    let labels = self.loops.last().ok_or("loop control outside loop")?;
                    self.line(format!(
                        "goto {};",
                        if matches!(statement, Statement::Break) {
                            &labels.1
                        } else {
                            &labels.0
                        }
                    ));
                }
            }
            // Every temporary lives in the registered root array. Clear its
            // roots at the same statement boundary as the NASM backend.
            let count = self.max_slot - mark;
            if count != 0 {
                self.line(format!("memset(&s[{mark}],0,{count}*sizeof(V));"));
            }
            self.line("ad_gc_collect();");
            self.line("}");
            self.next = mark;
        }
        Ok(())
    }
}
