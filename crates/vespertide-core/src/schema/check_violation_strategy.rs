//! What happens to rows that already violate a `CHECK` constraint being added to
//! an existing table.
//!
//! By default nothing: vespertide leaves the rows alone, the database refuses
//! the constraint while a row violates it, and the migration fails.
//! `NullifyViolatingColumn` clears the offending value and
//! `DeleteViolatingRows` deletes the row; they only run when the migration file
//! asks for them.
//!
//! On `PostgreSQL` and `SQLite` a refused migration is rolled back as a whole.
//! `MySQL` commits every DDL statement, so whatever the same migration did
//! before the refused statement stays applied.
//!
//! `#[non_exhaustive]` so additional strategies can be added in a future minor
//! release without breaking downstream `match`es.

use serde::{Deserialize, Serialize};

use crate::schema::names::ColumnName;

/// How `AddConstraint(Check)` should handle pre-existing rows that
/// violate the CHECK predicate.
///
/// "Violation" is computed statically by the narrow-shape parser in
/// `vespertide-planner::validate::check_default` and the cleanup SQL is
/// emitted by `vespertide-query::sql::add_constraint::check`. CHECK
/// expressions that exceed the narrow shape (function calls, AND/OR
/// composition, subqueries) are skipped by the detector, so the revision
/// CLI does not ask about them and the default applies.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum CheckViolationStrategy {
    /// Leave the rows alone and let the migration fail if any of them violates
    /// the predicate. The default, omitted from the JSON wire format.
    #[default]
    RejectViolatingRows,
    /// Set the named column of every violating row to `NULL` ahead of
    /// the `ADD CONSTRAINT`. The row is preserved; only the failing
    /// value is cleared.
    ///
    /// Only applicable when `column` is nullable in the baseline; the
    /// SQL generator emits a runtime SQL error otherwise (UPDATE ...
    /// SET col = NULL violates the existing NOT NULL). The revision
    /// CLI's narrow-shape parser identifies the target column
    /// automatically; the user rarely sets this directly in the model
    /// JSON.
    NullifyViolatingColumn {
        /// Which column receives `SET = NULL`. Narrow-shape CHECKs
        /// always reduce to a single column, so this is the only
        /// column the cleanup affects.
        column: ColumnName,
    },
    /// Delete the violating rows outright ahead of the
    /// `ADD CONSTRAINT`. Use when the violating rows are themselves
    /// invalid (logically dangling records).
    DeleteViolatingRows,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_leaves_the_rows_alone() {
        let s = CheckViolationStrategy::default();
        assert_eq!(s, CheckViolationStrategy::RejectViolatingRows);
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"reject_violating_rows"}"#);
        let back: CheckViolationStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_nullify() {
        let s = CheckViolationStrategy::NullifyViolatingColumn {
            column: "price".into(),
        };
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"nullify_violating_column","column":"price"}"#);
        let back: CheckViolationStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn serde_roundtrip_delete() {
        let s = CheckViolationStrategy::DeleteViolatingRows;
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"{"kind":"delete_violating_rows"}"#);
        let back: CheckViolationStrategy = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
    }
}
