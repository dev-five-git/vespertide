//! What happens to duplicates that are already in the table when a PRIMARY KEY
//! is added to existing columns.
//!
//! By default nothing: vespertide leaves the rows alone, the database refuses
//! the key while duplicates exist, and the migration fails. `DeleteDuplicates`
//! deletes rows, and only runs when the migration file asks for it.
//!
//! NULLs in the chosen columns are a separate matter, handled by `fill_with`
//! (`MigrationAction::AddColumn.fill_with`, `ModifyColumnDefault.backfill`):
//! the revision CLI asks for a value for every nullable column of the key.
//!
//! Same shape as [`UniqueConstraintStrategy`], kept a separate type so the
//! constraint family is explicit at every call site.
//!
//! [`UniqueConstraintStrategy`]: crate::schema::UniqueConstraintStrategy
//!
//! On `PostgreSQL` and `SQLite` a refused migration is rolled back as a whole.
//! `MySQL` commits every DDL statement, so whatever the same migration did
//! before the refused statement stays applied.
//!
//! `#[non_exhaustive]` so additional strategies can be added in a future minor
//! release without breaking downstream `match`es.

use serde::{Deserialize, Serialize};

use crate::schema::unique_strategy::KeepPolicy;

/// How `AddConstraint(PrimaryKey)` should handle pre-existing
/// duplicate rows in the chosen column set.
///
/// `KeepPolicy` is reused from `UniqueConstraintStrategy` (F2) -
/// "First" / "Last" are defined by the table's surviving primary-key
/// or row identity ordering. The cleanup SQL is emitted by
/// `vespertide-query::sql::add_constraint::primary_key`.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum PrimaryKeyAdditionStrategy {
    /// Leave the rows alone and let the migration fail if there are duplicates.
    /// The default, omitted from the JSON wire format.
    #[default]
    RejectDuplicates,
    /// Emit a `DELETE` statement ahead of `ADD CONSTRAINT PRIMARY KEY`
    /// so only one row per group of new-PK duplicates survives.
    DeleteDuplicates {
        /// Which row of each duplicate group is preserved.
        keep: KeepPolicy,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_leaves_the_rows_alone() {
        let s = PrimaryKeyAdditionStrategy::default();
        assert_eq!(s, PrimaryKeyAdditionStrategy::RejectDuplicates);
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"reject_duplicates"}"#);
        let back: PrimaryKeyAdditionStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_first() {
        let s = PrimaryKeyAdditionStrategy::DeleteDuplicates {
            keep: KeepPolicy::First,
        };
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"delete_duplicates","keep":"first"}"#);
        let back: PrimaryKeyAdditionStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_last() {
        let s = PrimaryKeyAdditionStrategy::DeleteDuplicates {
            keep: KeepPolicy::Last,
        };
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"delete_duplicates","keep":"last"}"#);
        let back: PrimaryKeyAdditionStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }
}
