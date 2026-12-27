//! `sophialang.toml`: which language a tree of source files is written in
//! (SPEC-012 §3). It declares what this program implements; a difference is
//! refused. See `config.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use sophialang_core::{NORMALISER, Term};
use sophialang_syntax::resolve::{BUILTINS, infix_prec};
use sophialang_syntax::{EmptyEnv, Limits, Profile, parse_text};

pub const FILE_NAME: &str = "sophialang.toml";
/// The largest configuration read, in bytes.
pub const MAX_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: u32,
    pub stage: String,
    pub identity: Identity,
    pub syntax: Syntax,
    #[serde(default)]
    pub checks: Checks,
}

/// What can change ids.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub normaliser: String,
    pub types: BTreeSet<String>,
    pub functions: BTreeSet<String>,
    /// Each primitive the files may use, with its type.
    pub prims: BTreeMap<String, String>,
}

/// What changes no id.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Syntax {
    pub function: String,
    pub blocks: String,
    pub annotation: String,
    /// Infix operator → precedence group.
    pub operators: BTreeMap<String, String>,
}

/// The checks a tree asks for, besides the mandatory ones. They change no id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    /// The type checker, `"simple"`. Without it no types are checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<String>,
}

const GROUPS: [(&str, u8); 3] = [("comparison", 1), ("sum", 2), ("product", 3)];

impl Config {
    /// Reads and checks a configuration. The error names the entry.
    pub fn parse(text: &str) -> Result<Config, String> {
        let config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        config.check()?;
        Ok(config)
    }

    fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!("`format` {} is not supported (1 is)", self.format));
        }
        match self.stage.as_str() {
            "growing" => {}
            "frozen" => return Err("`stage = \"frozen\"` is not built yet (B-122)".into()),
            s => {
                return Err(format!(
                    "`stage` {s:?} is neither \"growing\" nor \"frozen\""
                ));
            }
        }
        same("identity.normaliser", &self.identity.normaliser, NORMALISER)?;
        let (types, functions) = built_ins();
        same_set("identity.types", &self.identity.types, &types)?;
        same_set("identity.functions", &self.identity.functions, &functions)?;
        for (name, ty) in &self.identity.prims {
            let text = format!("postulate t :: {ty}\n");
            let read = parse_text(&EmptyEnv, "", &text, Limits::default());
            let problem = match read {
                Ok((items, warnings)) if items.len() == 1 => {
                    warnings.first().map(|w| w.message.clone())
                }
                Ok(_) => Some("it is more than one type".into()),
                Err(e) => e.first().map(|d| d.message.clone()),
            };
            if let Some(p) = problem {
                return Err(format!("`identity.prims.{name}` is not a type: {p}"));
            }
        }
        if let Some(t) = &self.checks.types
            && t != "simple"
        {
            return Err(format!(
                "`checks.types`: this program has no type checker {t:?} (\"simple\" is one)"
            ));
        }
        let julia = Profile::julia();
        same("syntax.function", &self.syntax.function, &julia.kw_function)?;
        same("syntax.blocks", &self.syntax.blocks, "end")?;
        same(
            "syntax.annotation",
            &self.syntax.annotation,
            &julia.annotation,
        )?;
        for (op, group) in &self.syntax.operators {
            let level = GROUPS.iter().find(|(g, _)| g == group).map(|(_, l)| *l);
            if level.is_none() || level != infix_prec(op) {
                return Err(format!(
                    "`syntax.operators`: this program does not read `{op}` as an operator of group {group:?}"
                ));
            }
        }
        let missing = BUILTINS
            .iter()
            .find(|b| infix_prec(b).is_some() && !self.syntax.operators.contains_key(**b));
        match missing {
            Some(op) => Err(format!("`syntax.operators` lacks `{op}`")),
            None => Ok(()),
        }
    }

    /// The types of the primitives, of a configuration that was checked.
    pub fn prim_types(&self) -> HashMap<String, Term> {
        let read = |ty: &str| {
            let text = format!("postulate t :: {ty}\n");
            let (items, _) = parse_text(&EmptyEnv, "", &text, Limits::default()).ok()?;
            items.first()?.definition().ty.clone()
        };
        let prims = self.identity.prims.iter();
        prims
            .filter_map(|(name, ty)| Some((name.clone(), read(ty)?)))
            .collect()
    }

    /// The configuration of the language this program implements, without
    /// primitives. A new tree starts from it.
    pub fn current() -> Config {
        let (types, functions) = built_ins();
        let julia = Profile::julia();
        let group = |op: &str| {
            let level = infix_prec(op)?;
            let (name, _) = GROUPS.iter().find(|(_, l)| *l == level)?;
            Some((op.to_string(), name.to_string()))
        };
        Config {
            format: 1,
            stage: "growing".into(),
            identity: Identity {
                normaliser: NORMALISER.into(),
                types,
                functions,
                prims: BTreeMap::new(),
            },
            syntax: Syntax {
                function: julia.kw_function,
                blocks: "end".into(),
                annotation: julia.annotation,
                operators: BUILTINS.iter().filter_map(|op| group(op)).collect(),
            },
            checks: Checks::default(),
        }
    }
}

/// The built-in types and functions: a type starts with a capital.
fn built_ins() -> (BTreeSet<String>, BTreeSet<String>) {
    BUILTINS
        .iter()
        .map(|b| b.to_string())
        .partition(|b| is_type(b))
}

pub(crate) fn is_type(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

fn same(entry: &str, found: &str, supported: &str) -> Result<(), String> {
    if found == supported {
        return Ok(());
    }
    Err(format!(
        "`{entry}` is {found:?}, but this program implements {supported:?}"
    ))
}

fn same_set(
    entry: &str,
    found: &BTreeSet<String>,
    supported: &BTreeSet<String>,
) -> Result<(), String> {
    if let Some(x) = found.difference(supported).next() {
        return Err(format!("`{entry}`: this program has no `{x}`"));
    }
    match supported.difference(found).next() {
        Some(x) => Err(format!("`{entry}` lacks `{x}`")),
        None => Ok(()),
    }
}
