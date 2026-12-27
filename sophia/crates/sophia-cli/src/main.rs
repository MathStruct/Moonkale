//! The `sophia` command (Milestones M1). See `main.md`.
//!
//! ```text
//! sophia [--store PATH] [--backend sqlite|redb|lmdb|duckdb] <command>
//!   init                      create an empty store
//!   build FOLDER              build the store from a folder of .sph files (SPEC-012)
//!   test [--world ID]         run the store's `test`s that have no result yet,
//!                             or all of them with the methods of an older world
//!   test FOLDER               run the `test`s of a folder of .sph files; no store
//!   sample                    load the sample program (SPEC-004 §9)
//!   gen N [SEED]              load N synthetic definitions
//!   ls [PREFIX]               list names
//!   text NAME                 a definition as text, in the reader's profile
//!   edit NAME FILE            replace a definition with the text in FILE
//!   add NAMESPACE FILE        add the definitions in FILE
//!   profile [NAME]            show, or set, the reader's rendering profile
//!   show NAME|ID              a definition's record and core form
//!   deps NAME|ID              direct dependencies and dependants
//!   log [SINCE] [LIMIT]       the change log
//!   verify                    rehash every definition
//!   check                     the definitions that break a rule of the core
//!   stats                     counts and size on disk
//!   sql QUERY                 a read-only query over the views (SQLite only)
//!   query Q [ARG..] [FLAGS]   a query in Sophia's query language (SPEC-007);
//!                             Q is text, @FILE, or the name of a stored query;
//!                             --explain, --sql, --plain, --save NAME
//!   ingest-mm FILE [DB]       load a Metamath database as `mm.<DB>.<label>`
//!   ingest-code LANG PKG DIR  load a package's sources (julia, rust, python)
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sophia_hash::Digest;
use sophia_interface::{EditError, Interface, Key};
use sophia_store::query::{QueryLimits, Value};
use sophia_store::{Backend, Store, Target};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

fn usage() -> &'static str {
    "usage: sophia [--store PATH] [--backend sqlite|redb|lmdb|duckdb] <init|build FOLDER|test [FOLDER|--world ID]|sample|gen N [SEED]|ls [PREFIX]|text NAME|edit NAME FILE|add NS FILE|profile [NAME]|show NAME|deps NAME|log [SINCE] [LIMIT]|verify|check|stats|sql QUERY|query Q [ARG..] [--explain|--sql|--plain|--save NAME]|ingest-mm FILE [DB]|ingest-code LANG PKG DIR|reconstruct NAME>"
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut store_path: Option<PathBuf> = None;
    let mut backend = "sqlite".to_string();
    while let Some(a) = args.first().cloned() {
        match a.as_str() {
            "--store" | "--backend" => {
                let Some(value) = args.get(1).cloned() else {
                    eprintln!("sophia: {a} needs a value\n{}", usage());
                    return ExitCode::from(2);
                };
                if a == "--store" {
                    store_path = Some(value.into());
                } else {
                    backend = value;
                }
                args.drain(..2);
            }
            "-h" | "--help" => {
                println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            _ => break,
        }
    }
    let Some(cmd) = args.first().cloned() else {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    };
    if let [cmd, folder] = &args[..]
        && cmd == "test"
    {
        return match test(folder) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("sophia: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let path =
        store_path.unwrap_or_else(|| PathBuf::from(".sophia").join(format!("store.{backend}")));
    match open_and_run(&backend, &path, &cmd, &args[1..]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sophia: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Runs the tests of a folder of `.sph` files.
fn test(folder: &str) -> AnyResult<()> {
    let plan = sophia_build::Tree::read(Path::new(folder))?.plan()?;
    print_tests(&plan.run_tests(Default::default()))
}

/// Prints test results. An error when one did not pass.
fn print_tests(results: &[sophia_build::TestResult]) -> AnyResult<()> {
    for t in results {
        match &t.problem {
            None => println!("ok     {}", t.name),
            Some(why) => println!("FAILED {}: {why}", t.name),
        }
    }
    let count = |f: fn(&sophia_build::TestResult) -> bool| results.iter().filter(|t| f(t)).count();
    let failed = count(|t| t.problem.is_some());
    let kept = match count(|t| t.kept) {
        0 => String::new(),
        n => format!(", {n} known from before"),
    };
    println!("{} tests, {failed} failed{kept}", results.len());
    match failed {
        0 => Ok(()),
        n => Err(format!("{n} tests did not pass").into()),
    }
}

/// What a command does to the store.
#[derive(Clone, Copy, PartialEq)]
enum Access {
    /// Opened read-only: nothing is created, written or locked for writing.
    Read,
    /// Writes to a store that must be there.
    Change,
    /// Writes, and makes the store if there is none.
    Create,
}

/// The ID of `--world ID`.
fn world_of(args: &[String]) -> Option<&str> {
    match args {
        [flag, id] if flag == "--world" => Some(id),
        _ => None,
    }
}

fn access(cmd: &str, args: &[String]) -> AnyResult<Access> {
    Ok(match cmd {
        "init" | "build" | "sample" | "gen" | "add" | "ingest-code" | "ingest-mm" => Access::Create,
        "query" if args.iter().any(|a| a == "--save") => Access::Create,
        "edit" => Access::Change,
        "test" if args.is_empty() => Access::Change,
        "test" if world_of(args).is_some() => Access::Read,
        "test" => return Err("test [FOLDER|--world ID]".into()),
        "profile" if !args.is_empty() => Access::Change,
        "ls" | "text" | "profile" | "show" | "deps" | "log" | "verify" | "check" | "stats"
        | "sql" | "query" | "reconstruct" => Access::Read,
        other => return Err(format!("unknown command {other:?}\n{}", usage()).into()),
    })
}

fn open_and_run(backend: &str, path: &Path, cmd: &str, args: &[String]) -> AnyResult<()> {
    use sophia_store::duckdb_store::DuckDb;
    use sophia_store::lmdb_store::Lmdb;
    use sophia_store::redb_store::Redb;
    use sophia_store::sqlite::Sqlite;

    let access = access(cmd, args)?;
    if !matches!(backend, "sqlite" | "redb" | "lmdb" | "duckdb") {
        return Err(format!("unknown backend {backend:?}").into());
    }
    // Read, checked and hashed before the store is touched, or even made.
    let plan = match cmd {
        "build" => {
            let [folder] = args else {
                return Err("build FOLDER".into());
            };
            Some(sophia_build::Tree::read(Path::new(folder))?.plan()?)
        }
        _ => None,
    };
    let plan = plan.as_ref();
    // LMDB's store is a directory.
    let exists = if backend == "lmdb" {
        path.join("data.mdb").is_file()
    } else {
        path.is_file()
    };
    if access != Access::Create && !exists {
        return Err(format!("no store at {} (`sophia init` makes one)", path.display()).into());
    }
    if access == Access::Create
        && let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
    {
        std::fs::create_dir_all(dir)?;
    }
    let read = access == Access::Read;
    let no_sql = |what: &str| -> AnyResult<()> {
        Err(format!("{what} needs the sqlite or duckdb backend").into())
    };
    match backend {
        "sqlite" if read => run_on(Sqlite::open_read_only(path)?, read, plan, cmd, args, sql),
        "sqlite" => run_on(Sqlite::open(path)?, read, plan, cmd, args, sql),
        "redb" if read => run_on(
            Redb::open_read_only(path)?,
            read,
            plan,
            cmd,
            args,
            |_, _| no_sql("sql"),
        ),
        "redb" => run_on(Redb::open(path)?, read, plan, cmd, args, |_, _| {
            no_sql("sql")
        }),
        "lmdb" if read => run_on(
            Lmdb::open_read_only(path, Lmdb::DEFAULT_MAP_SIZE)?,
            read,
            plan,
            cmd,
            args,
            |_, _| no_sql("sql"),
        ),
        "lmdb" => run_on(Lmdb::open(path)?, read, plan, cmd, args, |_, _| {
            no_sql("sql")
        }),
        _ if read => run_on(DuckDb::open_read_only(path)?, read, plan, cmd, args, sql),
        _ => run_on(DuckDb::open(path)?, read, plan, cmd, args, sql),
    }
}

fn run_on<B: Backend + Sync>(
    b: B,
    read_only: bool,
    plan: Option<&sophia_build::Plan>,
    cmd: &str,
    args: &[String],
    sql: impl Fn(&Store<B>, &str) -> AnyResult<()>,
) -> AnyResult<()> {
    if let Some(plan) = plan {
        return build(plan, &Store::new(b).with_actor(actor()));
    }
    if cmd == "check" {
        return check(&Store::new(b));
    }
    if cmd == "test" {
        let store = Store::new(b).with_actor(actor());
        let world = world_of(args).map(|id| store.find_world(id)).transpose()?;
        let run = sophia_build::test_store(&store, Default::default(), world)?;
        println!("world  {}", run.world.short(12));
        return print_tests(&run.results);
    }
    let i = if read_only {
        Interface::open_read_only(b, actor())
    } else {
        Interface::open(b, actor())?
    };
    run(&i, cmd, args, sql)
}

/// Writes a planned tree and reports what changed since the last build.
fn build<B: Backend>(plan: &sophia_build::Plan, store: &Store<B>) -> AnyResult<()> {
    let r = plan.write(store)?;
    for p in &r.store.added {
        println!("+ {p}");
    }
    for p in &r.store.removed {
        println!("- {p}");
    }
    for (p, old, new) in &r.store.changed {
        println!("~ {p} {} -> {}", old.short(12), new.short(12));
    }
    for c in &r.captured {
        println!(
            "warning: in {}, `{}` meant {} and now means {}",
            c.name, c.path, c.was, c.now
        );
    }
    for e in &plan.remarks {
        println!("warning: {}:{}:{}: {}", e.file, e.line, e.column, e.message);
    }
    for e in &plan.undecided {
        println!("types not decided: {e}");
    }
    for p in &plan.incomplete {
        println!("incomplete: {p}");
    }
    for call in &plan.unmatched {
        println!("no method: {call}");
    }
    println!(
        "{} names: {} added, {} removed, {} changed",
        plan.ids().len(),
        r.store.added.len(),
        r.store.removed.len(),
        r.store.changed.len()
    );
    Ok(())
}

/// Reports the definitions that are not well-formed (SPEC-003 §7).
fn check<B: Backend>(store: &Store<B>) -> AnyResult<()> {
    let bad = sophia_build::check_store(store)?;
    for d in &bad {
        let name = match d.names.is_empty() {
            true => d.id.short(12),
            false => d.names.join(", "),
        };
        for f in &d.faults {
            println!("{name}: {f}");
        }
    }
    if !bad.is_empty() {
        return Err(format!("{} definitions are not well-formed", bad.len()).into());
    }
    println!("every definition is well-formed");
    Ok(())
}

fn actor() -> String {
    std::env::var("USER")
        .map(|u| format!("cli:{u}"))
        .unwrap_or_else(|_| "cli".into())
}

fn sql<B: Backend + sophia_store::query::ReadOnlyQuery>(
    store: &Store<B>,
    q: &str,
) -> AnyResult<()> {
    let t = sophia_store::query::ReadOnlyQuery::query_readonly(
        store.backend(),
        q,
        QueryLimits::default(),
    )?;
    print_table(&t);
    Ok(())
}

/// `sophia query`: text, @FILE or a stored query's name, then arguments in
/// parameter order (an `Id` argument may be a name), then flags.
fn query<B: Backend + Sync>(store: &Store<B>, args: &[String]) -> AnyResult<()> {
    use sophia_query::{Limits, Profile, Sort, Strategy, Val};
    let q = args.first().ok_or("query Q [ARG..]")?;
    let mut rest: Vec<&String> = args[1..].iter().collect();
    let flag = |rest: &mut Vec<&String>, f: &str| match rest.iter().position(|a| *a == f) {
        Some(i) => {
            rest.remove(i);
            true
        }
        None => false,
    };
    let (explain, show_sql, plain) = (
        flag(&mut rest, "--explain"),
        flag(&mut rest, "--sql"),
        flag(&mut rest, "--plain"),
    );
    let save = match rest.iter().position(|a| *a == "--save") {
        Some(i) if i + 1 < rest.len() => {
            let n = rest[i + 1].clone();
            rest.drain(i..=i + 1);
            Some(n)
        }
        Some(_) => return Err("--save NAME".into()),
        None => None,
    };
    if save.is_some() && (explain || show_sql || plain) {
        return Err("--save only stores the query: drop --explain, --sql and --plain".into());
    }
    let p = if let Some(file) = q.strip_prefix('@') {
        sophia_query::prepare_text(&std::fs::read_to_string(file)?)?
    } else if sophia_query::query_text(q).is_some() {
        sophia_query::prepare_text(q)?
    } else {
        sophia_query::load(store, q)?
    };
    if let Some(name) = save {
        sophia_query::save(store, &p, Some(&name))?;
        println!("saved {} as {name}", p.id.to_hex());
        return Ok(());
    }
    if rest.len() != p.query.params.len() {
        return Err(format!(
            "{} takes {} arguments ({})",
            p.names.query,
            p.query.params.len(),
            p.names.params.join(", ")
        )
        .into());
    }
    let mut params = Vec::new();
    for (a, s) in rest.iter().zip(&p.query.params) {
        params.push(match s {
            Sort::Id => Val::Id(lookup(store, a)?.digest()),
            Sort::Text => Val::Text(a.to_string()),
            Sort::Int => Val::Int(a.parse()?),
        });
    }
    let strategy = if plain {
        Strategy::Plain
    } else {
        Strategy::Auto
    };
    if explain {
        println!("# id {}\n{}", p.id.to_hex(), p.print(Profile::Julia));
        println!(
            "# result: ({})",
            p.checked
                .columns
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "# program ({}):\n{}",
            if plain || p.magic.is_none() {
                "as written"
            } else {
                "magic sets"
            },
            p.explain(strategy)
        );
        return Ok(());
    }
    if show_sql {
        println!("{}", p.to_sql(&params, strategy)?);
        return Ok(());
    }
    let t0 = std::time::Instant::now();
    let rows = store.read(|tx| {
        p.run(tx, &params, Limits::default(), strategy)
            .map_err(|e| sophia_store::StoreError::QueryRefused(e.to_string()))
    })?;
    let took = t0.elapsed();
    print_table(&rows.to_table());
    eprintln!(
        "({} rows, {:.2?}; {} lookups, {} scans, {} derived)",
        rows.rows.len(),
        took,
        rows.stats.lookups,
        rows.stats.scans,
        rows.stats.derived
    );
    Ok(())
}

fn moonkale_content_id_version() -> String {
    sophia_ingest::code::normaliser()
        .rsplit('@')
        .next()
        .unwrap_or("?")
        .to_string()
}

fn print_table(t: &sophia_store::query::Table) {
    println!("{}", t.columns.join("\t"));
    for row in &t.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| match v {
                Value::Null => "NULL".into(),
                Value::Int(i) => i.to_string(),
                Value::Real(r) => r.to_string(),
                Value::Text(s) => s.clone(),
                Value::Blob(b) => format!(
                    "x'{}'",
                    b.iter().map(|x| format!("{x:02x}")).collect::<String>()
                ),
            })
            .collect();
        println!("{}", cells.join("\t"));
    }
    if t.truncated {
        eprintln!("(truncated at {} rows)", t.rows.len());
    }
}

fn lookup<B: Backend>(store: &Store<B>, what: &str) -> AnyResult<Target> {
    if let Some(n) = store.resolve(what)? {
        return Ok(n.target);
    }
    if let Ok(d) = what.parse::<Digest>() {
        return Ok(match store.nominal(&d)? {
            Some(_) => Target::Nominal(d),
            None => Target::Content(d),
        });
    }
    // A short hex prefix: search names' targets and recent definitions.
    let (records, nominals) =
        store.read(|tx| Ok((tx.records_of_kind(None, usize::MAX)?, tx.nominal_ids()?)))?;
    let hits: Vec<Target> = records
        .into_iter()
        .map(Target::Content)
        .chain(nominals.into_iter().map(Target::Nominal))
        .filter(|t| t.digest().to_hex().starts_with(what))
        .collect();
    match hits.as_slice() {
        [t] => Ok(*t),
        [] => Err(format!("no name or id {what:?}").into()),
        _ => Err(format!("{what:?} is ambiguous ({} matches)", hits.len()).into()),
    }
}

/// The name `add` gives a definition that does not name itself: the file's.
fn name_of(file: &str) -> String {
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str());
    stem.unwrap_or("x")
        .replace(|c: char| !c.is_alphanumeric(), "_")
}

fn edit_error(e: EditError, text: &str) -> Box<dyn std::error::Error> {
    match e {
        EditError::Diagnostics(ds) => ds
            .iter()
            .map(|d| {
                let (l, c) = d.line_col(text);
                format!("{l}:{c}: {}", d.message)
            })
            .collect::<Vec<_>>()
            .join("\n")
            .into(),
        e => e.to_string().into(),
    }
}

fn run<B: Backend + Sync>(
    i: &Interface<B>,
    cmd: &str,
    args: &[String],
    sql: impl Fn(&Store<B>, &str) -> AnyResult<()>,
) -> AnyResult<()> {
    let store = i.store();
    match cmd {
        "text" => {
            let name = args.first().ok_or("text NAME")?;
            print!("{}", i.fetch_text(&Key::name(name))?.0);
        }
        "edit" => {
            let (name, file) = (
                args.first().ok_or("edit NAME FILE")?,
                args.get(1).ok_or("edit NAME FILE")?,
            );
            let text = std::fs::read_to_string(file)?;
            let (_, version) = i.fetch_text(&Key::name(name))?;
            let w = i
                .write_text(&Key::name(name), version, &text)
                .map_err(|e| edit_error(e, &text))?;
            for d in &w.warnings {
                let (l, c) = d.line_col(&text);
                eprintln!("{l}:{c}: warning: {}", d.message);
            }
            for (p, id) in &w.targets {
                println!("{p} -> {}", id.short(12));
            }
            if !w.stale_dependants.is_empty() {
                println!(
                    "{} definitions still use the old version",
                    w.stale_dependants.len()
                );
            }
        }
        "add" => {
            let (ns, file) = (
                args.first().ok_or("add NAMESPACE FILE")?,
                args.get(1).ok_or("add NAMESPACE FILE")?,
            );
            let text = std::fs::read_to_string(file)?;
            // Code names its own definitions; a stored query is saved under
            // the name given here: its own, after `query`, else the file's.
            let (name, text) = match sophia_query::query_text(&text) {
                Some((named, spaced)) => {
                    let own = named
                        .then(|| sophia_query::prepare_text(&spaced).ok())
                        .flatten()
                        .map(|p| p.names.query);
                    (own.unwrap_or_else(|| name_of(file)), spaced)
                }
                None => (name_of(file), text),
            };
            let (_, w) = i
                .create_text(&Key::ns(ns), &name, &text)
                .map_err(|e| edit_error(e, &text))?;
            for (p, id) in &w.targets {
                println!("{p} -> {}", id.short(12));
            }
        }
        "profile" => match args.first() {
            None => print!("{}", i.fetch_text(&Key::settings())?.0),
            Some(p) => {
                let (_, v) = i.fetch_text(&Key::settings())?;
                i.write_text(&Key::settings(), v, &format!("based_on = {p}\n"))
                    .map_err(|e| edit_error(e, p))?;
                println!("reader {} now uses a profile based on {p}", i.reader());
            }
        },
        "init" => {
            store.set_meta("format", b"sophia-store-v0")?;
            println!("initialised ({} backend)", store.backend().name());
        }
        "sample" => {
            let before = store.read(|tx| tx.record_count())?;
            i.load_sample()?;
            let after = store.read(|tx| tx.record_count())?;
            println!("{} new definitions", after - before);
        }
        "gen" => {
            let n: usize = args.first().ok_or("gen N [SEED]")?.parse()?;
            let seed: u64 = args.get(1).map(|s| s.parse()).transpose()?.unwrap_or(42);
            let program = sophia_bench::generate(seed, n, sophia_bench::Shape::default());
            let t = std::time::Instant::now();
            let records = sophia_bench::ingest(store, &program, 1000);
            println!(
                "{} definitions in {:.2} s",
                records.len(),
                t.elapsed().as_secs_f64()
            );
        }
        "ls" => {
            let prefix = args.first().map(String::as_str).unwrap_or("");
            for n in store.read(|tx| tx.names_under(prefix, usize::MAX))? {
                let (k, d) = match n.target {
                    Target::Content(d) => ("", d),
                    Target::Nominal(d) => (" (nominal)", d),
                };
                println!("{:<40} {}{}", n.path, d.short(12), k);
            }
        }
        "show" => {
            let what = args.first().ok_or("show NAME|ID")?;
            match lookup(store, what)? {
                Target::Nominal(id) => {
                    let n = store.nominal(&id)?.ok_or("unknown nominal entity")?;
                    println!(
                        "nominal {} {:?} ({}), relation version {}",
                        n.kind,
                        n.label,
                        id.short(12),
                        n.version
                    );
                    for m in store.methods(&id)? {
                        println!("  method {}", m.short(12));
                    }
                }
                Target::Content(id) => {
                    let r = store.record(&id)?.ok_or("not stored")?;
                    println!("id         {}", r.id);
                    println!("lang       {} ({})", r.lang, r.normaliser);
                    println!("kind       {}   status {}", r.kind, r.status.as_str());
                    println!(
                        "component  {} [{} of {}]",
                        r.component.short(12),
                        r.index,
                        r.component_size
                    );
                    println!("bytes      {}", r.bytes.len());
                    if r.lang == sophialang_core::LANG {
                        let d = sophialang_core::definition_of(&r)?;
                        println!("core       {d:#?}");
                    }
                }
            }
        }
        "deps" => {
            let what = args.first().ok_or("deps NAME|ID")?;
            let id = lookup(store, what)?.digest();
            let (r, dependants) = store.read(|tx| Ok((tx.record(&id)?, tx.dependants(&id)?)))?;
            if let Some(r) = r {
                for d in r.refs {
                    println!("uses     {}", d.short(12));
                }
                for d in r.nominal_refs {
                    println!("dispatch {}", d.short(12));
                }
            }
            for d in dependants {
                println!("used by  {}", d.short(12));
            }
        }
        "log" => {
            let since: u64 = args.first().map(|s| s.parse()).transpose()?.unwrap_or(0);
            let limit: usize = args.get(1).map(|s| s.parse()).transpose()?.unwrap_or(50);
            for e in store.changes_since(since, limit)?.entries {
                let d = |x: Option<Digest>| x.map(|d| d.short(10)).unwrap_or_else(|| "-".into());
                println!(
                    "{:>6} {:<15} {:<32} {} -> {}  {}",
                    e.seq,
                    e.op.as_str(),
                    e.subject,
                    d(e.old),
                    d(e.new),
                    e.actor
                );
            }
        }
        "verify" => {
            let ids = store.read(|tx| tx.records_of_kind(None, usize::MAX))?;
            let mut bad = Vec::new();
            let mut foreign = 0;
            for d in &ids {
                match store.verify(d) {
                    Ok(sophia_store::Verification::Valid) => {}
                    Ok(sophia_store::Verification::Foreign { .. }) => foreign += 1,
                    _ => bad.push(d),
                }
            }
            println!(
                "{} definitions, {} failed verification, {} from another tool's normal form (component sizes checked only)",
                ids.len(),
                bad.len(),
                foreign
            );
            for d in &bad {
                println!("  {}", d);
            }
            if !bad.is_empty() {
                return Err("verification failed".into());
            }
        }
        "stats" => {
            let (n, names, seq) = store.read(|tx| {
                Ok((
                    tx.record_count()?,
                    tx.names_under("", usize::MAX)?.len(),
                    tx.last_seq()?,
                ))
            })?;
            println!("backend      {}", store.backend().name());
            println!("definitions  {n}");
            println!("names        {names}");
            println!("log entries  {seq}");
            if let Some(b) = store.backend().size_on_disk() {
                println!("on disk      {:.1} MiB", b as f64 / 1048576.0);
            }
        }
        "sql" => sql(store, args.first().ok_or("sql QUERY")?)?,
        "query" => query(store, args)?,
        "ingest-code" => {
            let [lang, pkg, dir, ..] = args else {
                return Err("ingest-code LANG PKG DIR [--per-file]".into());
            };
            let ext = match lang.as_str() {
                "julia" => "jl",
                "rust" => "rs",
                "python" => "py",
                other => return Err(format!("unknown language {other}").into()),
            };
            let mut files = Vec::new();
            let mut stack = vec![std::path::PathBuf::from(dir)];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d)? {
                    let p = e?.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.extension().is_some_and(|x| x == ext) {
                        files.push((p.display().to_string(), std::fs::read_to_string(&p)?));
                    }
                }
            }
            files.sort();
            let t = std::time::Instant::now();
            // A package's root: `src/<name>.jl` named by Project.toml
            // (SPEC-008 §4), or DIR/PKG.jl.
            let root = sophia_ingest::module::package_root(std::path::Path::new(dir))
                .map(|(_, r)| r)
                .unwrap_or_else(|| std::path::Path::new(dir).join(format!("{pkg}.jl")));
            let r = if lang == "julia" && root.exists() && !args.iter().any(|a| a == "--per-file") {
                // A Julia package with a root file: one module, resolved
                // module-wide (SPEC-008).
                let (r, cross, generic) = sophia_ingest::store_module(store, pkg, &root)?;
                println!(
                    "module mode: {cross} of {} references cross files; {generic} calls to generic functions",
                    r.references
                );
                r
            } else {
                sophia_ingest::store_code(store, lang, pkg, &files)?
            };
            println!(
                "{pkg}: {} files, {} definitions, {} new records, {} generic functions ({} extending other modules) with {} methods, {} resolved references; {:.2?}",
                r.files,
                r.definitions,
                r.new_records,
                r.generics,
                r.extended,
                r.methods,
                r.references,
                t.elapsed()
            );
            for (f, e) in &r.refused {
                println!("  refused file {f}: {e}");
            }
            let refused: usize = r.refused_definitions.values().sum();
            if refused > 0 {
                println!(
                    "  {refused} definitions refused by the WP-66 v{} normal form:",
                    moonkale_content_id_version()
                );
                let mut v: Vec<_> = r.refused_definitions.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1));
                for (why, n) in v {
                    println!("    {n:>5}  {why}");
                }
            }
        }
        "ingest-mm" => {
            let file = args.first().ok_or("ingest-mm FILE [DB]")?;
            let db = args.get(1).cloned().unwrap_or_else(|| {
                std::path::Path::new(file)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("db")
                    .replace(['.', '-'], "_")
            });
            let t = std::time::Instant::now();
            let text = std::fs::read_to_string(file)?;
            // The source and its manifest are stored too, so the records can
            // be rebuilt and checked (`reconstruct ingest.mm.<db>`).
            let (r, _) = sophia_ingest::store_metamath_source(store, &db, &text, 1000)?;
            println!(
                "{}: {} assertions and {} proofs, {} new records ({} already stored); total {:.2?}",
                db,
                r.assertions,
                r.proofs,
                r.new_records,
                (r.assertions + r.proofs).saturating_sub(r.new_records),
                t.elapsed()
            );
            for (k, n) in &r.kinds {
                println!("  {k}: {n}");
            }
        }
        "reconstruct" => {
            // Rebuild an ingest's records from its stored sources and manifest,
            // and compare them with the stored ones (source.rs).
            let name = args
                .first()
                .ok_or("reconstruct NAME (e.g. ingest.jl.LinearAlgebra)")?;
            let m = store
                .resolve(name)?
                .ok_or_else(|| format!("no name {name}"))?
                .target
                .digest();
            let r = sophia_ingest::source::reconstruct(store, &m)?;
            println!(
                "{name} ({}): {} sources, {} bytes; {} records rebuilt, {} identical, {} missing, {} differing; {:.2?}",
                r.frontend,
                r.sources,
                r.source_bytes,
                r.rebuilt,
                r.identical,
                r.missing.len(),
                r.differing.len(),
                r.time
            );
            for (id, f) in r.differing.iter().take(10) {
                println!("  {} differs in {f}", id.to_hex());
            }
            if !r.ok() {
                return Err("reconstruction does not match the store".into());
            }
        }
        other => return Err(format!("unknown command {other:?}\n{}", usage()).into()),
    }
    Ok(())
}
