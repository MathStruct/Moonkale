//! A two-relation schema for the engine's own tests. See `test_schema.md`.

use crate::Schema;
use crate::ir::Sort;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Base {
    Def,
    Refs,
}

impl Schema for Base {
    const ALL: &'static [Base] = &[Base::Def, Base::Refs];

    fn name(self) -> &'static str {
        match self {
            Base::Def => "def",
            Base::Refs => "refs",
        }
    }

    fn sorts(self) -> &'static [Sort] {
        match self {
            Base::Def => &[Sort::Id, Sort::Text],
            Base::Refs => &[Sort::Id, Sort::Id],
        }
    }

    fn access_columns(self) -> &'static [usize] {
        &[0, 1]
    }
}
