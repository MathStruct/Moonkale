//! B-118: what keeps each function of a Julia package from being lowered to
//! sophialang core. Source for the table in `julia_lowering.md`.
//!
//! Run: `cargo run -p sophia-ingest --example julia_lowering -- ROOT.jl`

use std::collections::{BTreeMap, BTreeSet, HashMap};

use moonkale_content_id::{Budget, Syntax, parse};
use sophia_ingest::module::discover;

/// What the evaluator (B-127) runs: these operators on two numbers.
const OPERATORS: [&str; 10] = ["+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">="];

/// Names of `LinearAlgebra` used by packages like this one.
const LINEAR_ALGEBRA: &[&str] = &[
    "Adjoint",
    "BLAS",
    "Cholesky",
    "Diagonal",
    "Factorization",
    "Hermitian",
    "I",
    "LAPACK",
    "LinearAlgebra",
    "LowerTriangular",
    "PosDefException",
    "QR",
    "SingularException",
    "Symmetric",
    "Transpose",
    "UniformScaling",
    "UpperTriangular",
    "adjoint",
    "axpby!",
    "axpy!",
    "checksquare",
    "cholesky",
    "cholesky!",
    "cond",
    "det",
    "diag",
    "diagind",
    "diagm",
    "dot",
    "eigen",
    "eigvals",
    "inv",
    "isposdef",
    "issuccess",
    "issymmetric",
    "kron",
    "ldiv!",
    "lmul!",
    "logdet",
    "lu",
    "mul!",
    "norm",
    "qr",
    "qr!",
    "rdiv!",
    "rmul!",
    "svd",
    "tr",
    "transpose",
    "tril",
    "tril!",
    "triu",
    "triu!",
];

/// Calls that make or inspect arrays.
const ARRAY_CALLS: &[&str] = &[
    "Array",
    "Matrix",
    "Vector",
    "axes",
    "cat",
    "collect",
    "copy",
    "eachindex",
    "eachcol",
    "eachrow",
    "fill",
    "firstindex",
    "hcat",
    "lastindex",
    "length",
    "ndims",
    "ones",
    "reshape",
    "similar",
    "size",
    "vcat",
    "vec",
    "view",
    "zeros",
];

/// Macros that change nothing a first lowering must model.
const HINT_MACROS: &[&str] = &[
    "@inbounds",
    "@inline",
    "@noinline",
    "@simd",
    "@fastmath",
    "@doc",
];

/// Calls that stop with an exception.
const RAISES: &[&str] = &[
    "ArgumentError",
    "BoundsError",
    "DimensionMismatch",
    "DomainError",
    "error",
    "throw",
    "PosDefException",
    "SingularException",
    "MethodError",
];

/// Calls and operators on types as values.
const TYPE_CALLS: &[&str] = &[
    "convert",
    "eltype",
    "float",
    "one",
    "oftype",
    "promote_type",
    "typeof",
    "zero",
];

/// One function definition (a method, in Julia's words).
struct Method<'t> {
    file: usize,
    line: usize,
    name: String,
    signature: Syntax<'t>,
    body: Vec<Syntax<'t>>,
    /// Macros written around the definition.
    around: Vec<String>,
}

#[derive(Default)]
struct Found {
    blockers: BTreeSet<&'static str>,
    /// Called names that are no operator of the evaluator.
    calls: BTreeSet<String>,
    macros: BTreeSet<String>,
}

fn text<'a>(n: Syntax<'_>, src: &'a str) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

/// The named children, comments left out.
fn children<'t>(n: Syntax<'t>) -> Vec<Syntax<'t>> {
    let mut c = n.walk();
    n.named_children(&mut c)
        .filter(|x| !x.kind().ends_with("comment"))
        .collect()
}

/// The last part of `a.b.c`, or the name itself; `Base.:\` gives `\`.
fn last_name(s: &str) -> &str {
    let s = s.split('{').next().unwrap_or(s);
    let s = match s.rfind('.') {
        Some(i) if i + 1 < s.len() => &s[i + 1..],
        _ => s,
    };
    s.trim_start_matches(':')
}

/// The call that heads a signature, under `where` and a return type.
fn head_call(mut n: Syntax<'_>) -> Option<Syntax<'_>> {
    loop {
        match n.kind() {
            "call_expression" => return Some(n),
            "signature" | "where_expression" | "typed_expression" => n = *children(n).first()?,
            _ => return None,
        }
    }
}

fn find<'t>(n: Syntax<'t>, file: usize, src: &str, around: &[String], out: &mut Vec<Method<'t>>) {
    let kids = children(n);
    let method = |sig: Syntax<'t>, body: Vec<Syntax<'t>>, out: &mut Vec<Method<'t>>| {
        let name = match head_call(sig).and_then(|c| children(c).first().copied()) {
            Some(f) => text(f, src).to_string(),
            None => text(sig, src).to_string(),
        };
        out.push(Method {
            file,
            line: n.start_position().row + 1,
            name,
            signature: sig,
            body,
            around: around.to_vec(),
        });
    };
    match n.kind() {
        "function_definition" => {
            // `function f end` declares a function without a method.
            if let Some(sig) = kids.iter().find(|k| k.kind() == "signature") {
                let body = kids.iter().filter(|k| k.kind() != "signature");
                method(*sig, body.copied().collect(), out);
            }
        }
        "assignment" if kids.first().is_some_and(|k| head_call(*k).is_some()) => {
            method(kids[0], kids[kids.len() - 1..].to_vec(), out);
        }
        "macrocall_expression" => {
            let mut around = around.to_vec();
            around.extend(
                kids.iter()
                    .filter(|k| k.kind() == "macro_identifier")
                    .map(|k| text(*k, src).to_string()),
            );
            for k in kids {
                find(k, file, src, &around, out);
            }
        }
        "struct_definition" | "abstract_definition" | "const_statement" => {}
        _ => {
            for k in kids {
                find(k, file, src, around, out);
            }
        }
    }
}

/// Whether nothing of the function runs after `n`.
fn in_tail(mut n: Syntax<'_>) -> bool {
    while let Some(p) = n.parent() {
        match p.kind() {
            "function_definition" => return true,
            "block" => {
                if children(p).last().is_none_or(|l| l.id() != n.id()) {
                    return false;
                }
            }
            "if_statement" | "elseif_clause" | "else_clause" => {}
            _ => return false,
        }
        n = p;
    }
    true
}

struct Walk<'a> {
    src: &'a str,
    /// Methods per function name in the package.
    methods: &'a HashMap<String, usize>,
    found: Found,
}

impl Walk<'_> {
    fn block(&mut self, b: &'static str) {
        self.found.blockers.insert(b);
    }

    fn name_used(&mut self, name: &str) {
        if LINEAR_ALGEBRA.contains(&name) {
            self.block("LinearAlgebra");
        }
    }

    fn call(&mut self, callee: &str) {
        let name = last_name(callee);
        self.name_used(name);
        if OPERATORS.contains(&name) {
            return;
        }
        self.found.calls.insert(name.to_string());
        if ARRAY_CALLS.contains(&name) {
            self.block("arrays");
        } else if RAISES.contains(&name) {
            self.block("exceptions");
        } else if TYPE_CALLS.contains(&name) {
            self.block("types as values");
        } else if !LINEAR_ALGEBRA.contains(&name) {
            match self.methods.get(name) {
                Some(n) if *n > 1 => self.block("dispatch (several methods)"),
                Some(_) => {}
                None => self.block("a primitive or library call"),
            }
        }
        if name.ends_with('!') {
            self.block("mutation");
        }
    }

    fn walk(&mut self, n: Syntax<'_>, in_signature: bool) {
        let kids = children(n);
        match n.kind() {
            "for_statement" | "while_statement" => self.block("loops"),
            "break_statement" | "continue_statement" => self.block("loops"),
            "return_statement" if !in_tail(n) => self.block("early return"),
            "index_expression" | "matrix_expression" | "range_expression" => self.block("arrays"),
            "vector_expression" if n.parent().is_none_or(|p| p.kind() != "index_expression") => {
                self.block("arrays")
            }
            "comprehension_expression" | "generator" => {
                self.block("arrays");
                self.block("loops");
            }
            "assignment" | "compound_assignment_expression" if !in_signature => {
                let op = kids.iter().find(|k| k.kind() == "operator");
                if op.is_some_and(|o| text(*o, self.src).starts_with('.')) {
                    self.block("broadcasting");
                    self.block("mutation");
                }
                match kids.first().map(|k| k.kind()) {
                    Some("index_expression" | "field_expression") => self.block("mutation"),
                    Some("identifier") if n.kind() != "assignment" => self.block("updated local"),
                    Some("open_tuple" | "tuple_expression") => self.block("tuples"),
                    _ => {}
                }
            }
            "broadcast_call_expression" => self.block("broadcasting"),
            "adjoint_expression" => self.block("LinearAlgebra"),
            "tuple_expression" | "open_tuple" => self.block("tuples"),
            "string_literal" | "prefixed_string_literal" => self.block("strings"),
            "try_statement" => self.block("exceptions"),
            "arrow_function_expression" | "do_clause" => self.block("closures"),
            "function_definition" => self.block("closures"),
            "quote_expression" => self.block("symbols"),
            "splat_expression" => self.block("varargs or splat"),
            "macrocall_expression" => {
                for k in &kids {
                    if k.kind() == "macro_identifier" {
                        self.found.macros.insert(text(*k, self.src).to_string());
                    }
                }
            }
            "field_expression" => {
                // `Module.name` is a name, not a field of a value.
                let owner = kids.first().map(|k| text(*k, self.src)).unwrap_or("");
                if !owner.starts_with(char::is_uppercase) {
                    self.block("field access");
                }
            }
            "identifier" => self.name_used(text(n, self.src)),
            "call_expression" if !in_signature => {
                if let Some(f) = kids.first() {
                    let callee = text(*f, self.src).to_string();
                    self.call(&callee);
                }
            }
            "operator" => {
                let op = text(n, self.src);
                let assigns = n.parent().is_some_and(|p| {
                    matches!(p.kind(), "assignment" | "compound_assignment_expression")
                });
                if assigns || in_signature {
                } else if op == "isa" || op == "<:" {
                    self.block("types as values");
                } else if op == "\\" {
                    self.block("LinearAlgebra");
                } else if op.len() > 1 && op.starts_with('.') && op != ".." {
                    self.block("broadcasting");
                } else if !OPERATORS.contains(&op) && !["&&", "||", "!", "?", ":"].contains(&op) {
                    self.block("a primitive or library call");
                    self.found.calls.insert(op.to_string());
                }
            }
            _ => {}
        }
        for k in kids {
            self.walk(k, in_signature);
        }
    }

    fn signature(&mut self, sig: Syntax<'_>) {
        self.walk(sig, true);
        let Some(call) = head_call(sig) else { return };
        for list in children(call) {
            if list.kind() != "argument_list" {
                continue;
            }
            let text = text(list, self.src);
            let optional = children(list).iter().any(|a| {
                matches!(
                    a.kind(),
                    "assignment" | "named_argument" | "splat_expression"
                )
            });
            if optional || text.contains(';') {
                self.block("keyword, optional or vararg parameters");
            }
        }
    }
}

/// Names that stand for an array of a fixed number of dimensions, which is a
/// type argument in Julia.
const OF_RANK: &[&str] = &[
    "AbstractMatrix",
    "AbstractVecOrMat",
    "AbstractVector",
    "Matrix",
    "StridedMatrix",
    "StridedVector",
    "VecOrMat",
    "Vector",
];

/// What the parameters of a method ask of type arguments (SP-016).
fn type_arguments(sig: Syntax<'_>, src: &str) -> BTreeSet<&'static str> {
    let mut asks = BTreeSet::new();
    let Some(call) = head_call(sig) else {
        return asks;
    };
    let mut names = Vec::new();
    let lists = children(call);
    let mut work: Vec<(Syntax<'_>, bool)> = lists
        .iter()
        .filter(|k| k.kind() == "argument_list")
        .map(|k| (*k, false))
        .collect();
    while let Some((n, inside)) = work.pop() {
        let kids = children(n);
        let curly = kids
            .first()
            .filter(|_| n.kind() == "parametrized_type_expression");
        let owner = curly.map_or("", |k| text(*k, src));
        // A union's members are no arguments.
        let inner = !owner.is_empty() && owner != "Union";
        if inner {
            match last_name(owner) {
                "Type" => asks.insert("a type as an argument: `::Type{T}`"),
                "NTuple" | "Tuple" => asks.insert("a tuple's types"),
                _ => false,
            };
        }
        if n.kind() == "identifier" {
            let name = text(n, src);
            if inside {
                names.push(name.to_string());
            }
            if OF_RANK.contains(&name) {
                asks.insert("vector or matrix");
            }
        }
        if matches!(n.kind(), "quote_expression" | "integer_literal") && inside {
            asks.insert("a value: `Val{:x}`");
        }
        // An optional argument's default is no type.
        let kids: Vec<_> = match n.kind() {
            "assignment" | "named_argument" => kids.into_iter().take(1).collect(),
            _ => kids,
        };
        for (i, k) in kids.into_iter().enumerate() {
            // The type itself is no argument of itself.
            work.push((k, inside || inner && i > 0));
        }
    }
    let full = text(sig, src);
    let bounds = full.split_once("where").map_or("", |x| x.1);
    let vars: Vec<&str> = bounds
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .collect();
    for (i, n) in names.iter().enumerate() {
        if vars.contains(&n.as_str()) {
            if names[..i].contains(n) {
                asks.insert("one variable twice");
            }
            let bound = bounds
                .split_once(&format!("{n}<:"))
                .or_else(|| bounds.split_once(&format!("{n} <:")));
            if bound.is_some() {
                asks.insert("a bound: `where {T<:Real}`");
            }
        } else {
            asks.insert("a named type or constant");
        }
    }
    asks
}

fn main() {
    let root = std::env::args().nth(1).expect("root file");
    let d = discover(std::path::Path::new(&root)).unwrap();
    let trees: Vec<_> = d
        .files
        .iter()
        .map(|f| parse("julia", &f.text, &mut Budget::new()).unwrap())
        .collect();
    let mut methods = Vec::new();
    for (i, t) in trees.iter().enumerate() {
        find(t.root_node(), i, &d.files[i].text, &[], &mut methods);
    }
    let mut count: HashMap<String, usize> = HashMap::new();
    for m in &methods {
        *count.entry(last_name(&m.name).to_string()).or_default() += 1;
    }
    let mut by_blocker: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_number: BTreeMap<usize, usize> = BTreeMap::new();
    let mut calls: BTreeMap<String, usize> = BTreeMap::new();
    let mut macros: BTreeMap<String, usize> = BTreeMap::new();
    // For all methods, and for those that dispatch has to tell apart.
    let mut asked: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let package = std::path::Path::new(&root)
        .canonicalize()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    println!("file\tline\tfunction\tblockers\tcalls");
    for m in &methods {
        let src = &d.files[m.file].text;
        let mut w = Walk {
            src,
            methods: &count,
            found: Found::default(),
        };
        w.signature(m.signature);
        let mut asks = type_arguments(m.signature, src);
        if asks.iter().any(|a| *a != "vector or matrix") {
            asks.insert("any of these but the rank");
        }
        let several = usize::from(count[last_name(&m.name)] > 1);
        for a in asks {
            let n = asked.entry(a.to_string()).or_default();
            *n = (n.0 + 1, n.1 + several);
        }
        for b in &m.body {
            w.walk(*b, false);
        }
        let mut f = w.found;
        if count[last_name(&m.name)] > 1 {
            f.blockers.insert("one of several methods");
        }
        f.macros.extend(m.around.iter().cloned());
        if f.macros.iter().any(|x| !HINT_MACROS.contains(&x.as_str())) {
            f.blockers.insert("macros");
        }
        for b in &f.blockers {
            *by_blocker.entry(b).or_default() += 1;
        }
        *by_number.entry(f.blockers.len()).or_default() += 1;
        for c in &f.calls {
            if !count.contains_key(c) {
                *calls.entry(c.clone()).or_default() += 1;
            }
        }
        for c in &f.macros {
            *macros.entry(c.clone()).or_default() += 1;
        }
        let file = std::path::Path::new(&d.files[m.file].path)
            .canonicalize()
            .unwrap();
        println!(
            "{}\t{}\t{}\t{}\t{}",
            file.strip_prefix(&package).unwrap_or(&file).display(),
            m.line,
            m.name.replace(['\n', '\t'], " "),
            f.blockers.iter().copied().collect::<Vec<_>>().join("; "),
            f.calls.into_iter().collect::<Vec<_>>().join(" "),
        );
    }
    let table = |title: &str, rows: &BTreeMap<String, usize>, top: usize| {
        let mut v: Vec<_> = rows.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        eprintln!("\n{title}");
        for (k, n) in v.into_iter().take(top) {
            eprintln!("{n:5}  {k}");
        }
    };
    eprintln!(
        "{} files, {} dynamic includes, {} methods of {} functions",
        d.files.len(),
        d.dynamic.len(),
        methods.len(),
        count.len()
    );
    let blockers = by_blocker
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect();
    table("methods per blocker", &blockers, 40);
    let numbers = by_number
        .iter()
        .map(|(k, v)| (format!("{k} blockers"), *v))
        .collect();
    table("methods per number of blockers", &numbers, 40);
    table("outside calls, by methods using them", &calls, 30);
    table("macros", &macros, 30);
    eprintln!("\nwhat parameters ask of type arguments (of these, one of several methods)");
    for (k, (all, several)) in asked {
        eprintln!("{all:5} ({several:3})  {k}");
    }
}
