//! What happens to orphan rows that are already in the table when a
//! `FOREIGN KEY` is added to existing columns.
//!
//! By default nothing: vespertide leaves the rows alone, the database refuses
//! the key while a row references a parent that does not exist, and the
//! migration fails. `NullifyOrphans` clears the dangling references and
//! `DeleteOrphans` deletes the rows; they only run when the migration file asks
//! for them.
//!
//! `SQLite` does not look at existing rows by itself. The migration runtime
//! checks them, unless the connection has `foreign_keys` turned off.
//!
//! On `PostgreSQL` and `SQLite` a refused migration is rolled back as a whole.
//! `MySQL` commits every DDL statement, so whatever the same migration did
//! before the refused statement stays applied.
//!
//! `#[non_exhaustive]` so additional strategies can be added in a future minor
//! release without breaking downstream `match`es.

use serde::{Deserialize, Serialize};

/// How `AddConstraint(ForeignKey)` should handle pre-existing orphan
/// rows ? child rows whose FK column(s) reference a value that does
/// not exist in the parent table.
///
/// "Orphan" is computed via the standard SQL `NOT EXISTS` correlated
/// subquery against the parent table; see
/// `vespertide-query::sql::add_constraint::foreign_key` for the emitted
/// SQL pattern.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ForeignKeyOrphanStrategy {
    /// Leave the rows alone and let the migration fail if there are orphans.
    /// The default, omitted from the JSON wire format.
    #[default]
    RejectOrphans,
    /// Set the FK column(s) of orphan child rows to `NULL` ahead of the
    /// `ADD CONSTRAINT`. The row is preserved; only the dangling
    /// reference is cleared.
    ///
    /// Only applicable when **every** column of the FK is nullable; the
    /// SQL generator falls back to a runtime error if the user picks
    /// this strategy on a NOT NULL column set.
    NullifyOrphans,
    /// Delete the orphan child rows outright ahead of the
    /// `ADD CONSTRAINT`. Use when the orphan rows are themselves
    /// invalid (logically dangling records).
    DeleteOrphans,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_leaves_the_rows_alone() {
        let s = ForeignKeyOrphanStrategy::default();
        assert_eq!(s, ForeignKeyOrphanStrategy::RejectOrphans);
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"reject_orphans"}"#);
        let back: ForeignKeyOrphanStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_nullify() {
        let s = ForeignKeyOrphanStrategy::NullifyOrphans;
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"nullify_orphans"}"#);
        let back: ForeignKeyOrphanStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_delete() {
        let s = ForeignKeyOrphanStrategy::DeleteOrphans;
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"delete_orphans"}"#);
        let back: ForeignKeyOrphanStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }
}
