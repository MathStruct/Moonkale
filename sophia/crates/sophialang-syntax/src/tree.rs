//! Source files (SPEC-012): each names its namespace, and all files of a tree
//! are elaborated together, as one text. See `tree.md`.

use std::collections::HashMap;

use crate::ast::{SBody, SItem};
use crate::diagnostic::{Diagnostic, Span};
use crate::elab::{InTree, Item, elaborate_in_tree};
use crate::lexer::Limits;
use crate::places::Places;

/// A parsed `.sph` file.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFile {
    pub namespace: String,
    pub items: Vec<SItem>,
}

/// A definition of the tree. `Term::Draft(i)` in it is the tree's i-th item.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeItem {
    /// Index of its file.
    pub file: usize,
    pub namespace: String,
    /// The full name.
    pub path: String,
    pub name_span: Span,
    pub item: Item,
    /// Where the nodes of its definition are written.
    pub places: Places,
    /// The non-local paths it was resolved with, as written, sorted.
    pub uses: Vec<String>,
    /// Whether it writes `@index`, which needs the pinned type.
    pub indexed: bool,
}

/// A diagnostic of the `file`-th file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiagnostic {
    pub file: usize,
    pub diagnostic: Diagnostic,
    /// Another place it is about: (file, range).
    pub other: Option<(usize, Span)>,
}

pub fn parse_file(text: &str, limits: Limits) -> Result<SourceFile, Diagnostic> {
    std::panic::catch_unwind(|| crate::parser::parse_file(text, limits))
        .unwrap_or_else(|_| Err(Diagnostic::error(Span::default(), "the parser panicked")))
        .map(|(namespace, items)| SourceFile { namespace, items })
}

/// Elaborates all files as one text. Names resolve among the files'
/// definitions, innermost namespace first, then among the built-ins. A name
/// that does not resolve is an error here, as is a full name defined twice.
/// Every error found is returned.
pub fn elaborate_files(files: Vec<SourceFile>) -> Result<Vec<TreeItem>, Vec<FileDiagnostic>> {
    let mut items: Vec<SItem> = Vec::new();
    let mut at: Vec<(usize, String)> = Vec::new();
    for (file, f) in files.into_iter().enumerate() {
        for it in f.items {
            items.push(it);
            at.push((file, f.namespace.clone()));
        }
    }
    let paths: Vec<String> = items
        .iter()
        .zip(&at)
        .map(|(it, (_, ns))| format!("{ns}.{}", it.name))
        .collect();
    let mut errors = Vec::new();
    let mut by_name: HashMap<String, u32> = HashMap::with_capacity(items.len());
    for (k, p) in paths.iter().enumerate() {
        // A method has no name.
        if matches!(items[k].body, SBody::Method { .. }) {
            continue;
        }
        if let Some(first) = by_name.get(p) {
            let first = *first as usize;
            errors.push(FileDiagnostic {
                file: at[k].0,
                diagnostic: Diagnostic::error(
                    items[k].name_span,
                    format!("`{p}` is defined twice"),
                ),
                other: Some((at[first].0, items[first].name_span)),
            });
        } else {
            by_name.insert(p.clone(), k as u32);
        }
    }
    let mut out = Vec::with_capacity(items.len());
    for (k, (file, ns)) in at.iter().enumerate() {
        let error = |diagnostic| FileDiagnostic {
            file: *file,
            diagnostic,
            other: None,
        };
        match elaborate_in_tree(&items, &by_name, ns, k) {
            Ok(InTree {
                item,
                places,
                warnings,
                uses,
                indexed,
            }) => {
                // The only warnings are names that do not resolve.
                errors.extend(warnings.into_iter().map(|w| {
                    error(Diagnostic::error(
                        w.span,
                        w.message.replace("; stored as unresolved", ""),
                    ))
                }));
                out.push(TreeItem {
                    file: *file,
                    namespace: ns.clone(),
                    path: paths[k].clone(),
                    name_span: items[k].name_span,
                    item,
                    places,
                    uses,
                    indexed,
                });
            }
            Err(d) => errors.push(error(d)),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        errors.sort_by_key(|e| (e.file, e.diagnostic.span.start));
        Err(errors)
    }
}
