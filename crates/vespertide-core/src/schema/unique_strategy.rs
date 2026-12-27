//! What happens to duplicates that are already in the table when a UNIQUE
//! constraint is added to existing columns.
//!
//! By default nothing: vespertide leaves the rows alone, the database refuses
//! the constraint while duplicates exist, and the migration fails. Which of the
//! duplicates is the right one is for the owner of the data to decide.
//! `DeleteDuplicates` deletes rows, and only runs when the migration file asks
//! for it.
//!
//! On `PostgreSQL` and `SQLite` a refused migration is rolled back as a whole.
//! `MySQL` commits every DDL statement, so whatever the same migration did
//! before the refused statement stays applied.
//!
//! `#[non_exhaustive]` so additional strategies can be added in a future minor
//! release without breaking downstream `match`es.

use serde::{Deserialize, Serialize};

/// How `AddConstraint(Unique)` should handle pre-existing duplicate rows.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum UniqueConstraintStrategy {
    /// Leave the rows alone and let the migration fail if there are duplicates.
    /// The default, omitted from the JSON wire format.
    #[default]
    RejectDuplicates,
    /// Emit a `DELETE` statement just before the `ADD CONSTRAINT` so only
    /// one row per group of duplicates survives. `keep` picks which one.
    DeleteDuplicates {
        /// Which row of each duplicate group is preserved. See
        /// [`KeepPolicy`].
        keep: KeepPolicy,
    },
}

/// Which row of a duplicate group is kept when `DeleteDuplicates` runs.
///
/// "First" / "Last" are defined by the table's PRIMARY KEY ordering:
/// `First = MIN(pk)`, `Last = MAX(pk)`. Requires a single-column PK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum KeepPolicy {
    /// Keep the row with the smallest primary-key value.
    First,
    /// Keep the row with the largest primary-key value.
    Last,
}
