//! The Sophia store: content-addressed definitions of any language, names,
//! nominal entities and their versioned relations, lineages, annotations,
//! derived facts and the change log, over interchangeable backends.
//! See `sophia_store.md` and SPEC-001.

pub mod backend;
mod batch;
pub mod codec;
mod comment_sets;
pub mod dispatch;
mod error;
pub mod folder;
pub mod logic;
pub mod query;
pub mod source_build;
pub mod types;

#[cfg(feature = "duckdb")]
pub mod duckdb_store;
#[cfg(any(feature = "redb", feature = "lmdb"))]
pub mod kv;
#[cfg(feature = "lmdb")]
pub mod lmdb_store;
#[cfg(feature = "redb")]
pub mod redb_store;
#[cfg(feature = "sqlite")]
pub mod sqlite;

pub use backend::{Backend, ReadTx, WriteTx};
pub use batch::{Batch, BatchReport};
pub use comment_sets::{
    COMMENTS, CommentSet, Comments, NamespaceComments, comments_in, namespace_comments_in,
};
pub use dispatch::{Call, Dispatch, Resolution, Signature, TypeDecl};
pub use error::StoreError;
pub use folder::{
    FileGeneric, FileIngest, FileManifest, FileProposal, FileReport, Proposal, TextSource,
};
pub use logic::{AddReport, Store, UpdateReport, Verification, validate_path};
pub use source_build::{SourceBuild, SourceRelation, SourceReport};
pub use types::*;
