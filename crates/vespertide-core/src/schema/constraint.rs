use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::schema::{
    ReferenceAction,
    check_violation_strategy::CheckViolationStrategy,
    fk_orphan_strategy::ForeignKeyOrphanStrategy,
    names::{ColumnName, TableName},
    pk_addition_strategy::PrimaryKeyAdditionStrategy,
    unique_strategy::UniqueConstraintStrategy,
};

/// `serde(skip_serializing_if)` helper: the common case, leaving existing rows
/// alone, is omitted from the JSON wire format.
fn is_default<T: Default + PartialEq>(strategy: &T) -> bool {
    *strategy == T::default()
}

/// A table-level constraint produced by [`TableDef::normalize`].
///
/// Inline column constraints (`primary_key`, `unique`, `index`, `foreign_key`) declared in model
/// JSON files are converted into `TableConstraint` variants during normalization. You rarely
/// construct these directly; the planner and SQL generator consume them.
///
/// This enum is `#[non_exhaustive]`: new variants may be added in future releases.
/// Downstream `match` expressions should include a wildcard arm.
///
/// [`TableDef::normalize`]: crate::schema::TableDef::normalize
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case", tag = "type")]
#[non_exhaustive]
pub enum TableConstraint {
    /// Primary key constraint, optionally with auto-increment (serial / identity) semantics.
    ///
    /// `strategy` controls how pre-existing duplicate rows in the
    /// chosen column set are handled when this constraint is added to
    /// an already-populated table. The default is
    /// [`PrimaryKeyAdditionStrategy::RejectDuplicates`]
    /// (omitted from the JSON wire format). NULL violations on PK
    /// columns are handled separately by the F1 `fill_with` mechanism;
    /// the revision CLI prompts for fill values on every nullable PK
    /// column.
    ///
    /// `strategy` is **stripped from `model.schema.json`** but
    /// **preserved in `migration.schema.json`**.
    PrimaryKey {
        #[serde(default)]
        auto_increment: bool,
        columns: Vec<ColumnName>,
        #[serde(default, skip_serializing_if = "is_default")]
        strategy: PrimaryKeyAdditionStrategy,
    },
    /// Unique constraint ensuring no two rows share the same value(s) in the listed columns.
    ///
    /// `strategy` controls how pre-existing duplicate rows are handled when
    /// this constraint is added to an already-populated table. The default
    /// is [`UniqueConstraintStrategy::RejectDuplicates`] (omitted from the
    /// JSON wire format): the rows are left alone and the migration fails.
    /// `DeleteDuplicates` emits a pre-cleanup step ahead of `ADD CONSTRAINT`.
    ///
    /// `strategy` is **stripped from `model.schema.json`** by the
    /// schema generator (`vespertide-schema-gen`), but **preserved in
    /// `migration.schema.json`** since migration files carry the
    /// revision CLI's stamped choice.
    Unique {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        columns: Vec<ColumnName>,
        #[serde(default, skip_serializing_if = "is_default")]
        strategy: UniqueConstraintStrategy,
    },
    /// Foreign key constraint linking columns in this table to columns in another table.
    ///
    /// `orphan_strategy` controls how pre-existing orphan rows are
    /// handled when this constraint is added to an already-populated
    /// table. The default is [`ForeignKeyOrphanStrategy::RejectOrphans`]
    /// (omitted from the JSON wire format): the rows are left alone and the
    /// migration fails.
    ///
    /// `orphan_strategy` is **stripped from `model.schema.json`** by
    /// the schema generator but **preserved in `migration.schema.json`**.
    ForeignKey {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        columns: Vec<ColumnName>,
        ref_table: TableName,
        ref_columns: Vec<ColumnName>,
        on_delete: Option<ReferenceAction>,
        on_update: Option<ReferenceAction>,
        #[serde(default, skip_serializing_if = "is_default")]
        orphan_strategy: ForeignKeyOrphanStrategy,
    },
    /// Arbitrary SQL CHECK expression enforced by the database on every write.
    ///
    /// `strategy` controls how pre-existing violating rows are handled when
    /// this constraint is added to an already-populated table. The default
    /// is [`CheckViolationStrategy::RejectViolatingRows`] (omitted from the
    /// JSON wire format): the rows are left alone and the migration fails.
    /// The revision CLI offers the others only when the expression matches a
    /// narrow recognisable shape (`<col> <op> <literal>` or `<col> IN (...)`).
    ///
    /// `strategy` is **stripped from `model.schema.json`** but
    /// **preserved in `migration.schema.json`**.
    Check {
        name: String,
        expr: String,
        #[serde(default, skip_serializing_if = "is_default")]
        strategy: CheckViolationStrategy,
    },
    /// Non-unique index to speed up queries on the listed columns.
    Index {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        columns: Vec<ColumnName>,
    },
}

/// Lightweight tag identifying the kind of a [`TableConstraint`] without carrying its data.
///
/// Returned by [`TableConstraint::kind`] and useful for filtering or grouping constraints without
/// pattern-matching on the full enum.
///
/// This enum is `#[non_exhaustive]`: new variants may be added in future releases.
/// Downstream `match` expressions should include a wildcard arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ConstraintKind {
    /// Identifies a [`TableConstraint::PrimaryKey`] constraint.
    PrimaryKey,
    /// Identifies a [`TableConstraint::ForeignKey`] constraint.
    ForeignKey,
    /// Identifies a [`TableConstraint::Unique`] constraint.
    Unique,
    /// Identifies a [`TableConstraint::Check`] constraint.
    Check,
    /// Identifies a [`TableConstraint::Index`] constraint.
    Index,
}

impl TableConstraint {
    /// Returns the high-level kind of this constraint.
    #[must_use]
    pub fn kind(&self) -> ConstraintKind {
        match self {
            TableConstraint::PrimaryKey { .. } => ConstraintKind::PrimaryKey,
            TableConstraint::ForeignKey { .. } => ConstraintKind::ForeignKey,
            TableConstraint::Unique { .. } => ConstraintKind::Unique,
            TableConstraint::Check { .. } => ConstraintKind::Check,
            TableConstraint::Index { .. } => ConstraintKind::Index,
        }
    }

    /// Returns the columns referenced by this constraint.
    /// For Check constraints, returns an empty slice (expression-based, not column-based).
    pub fn columns(&self) -> &[ColumnName] {
        match self {
            TableConstraint::PrimaryKey { columns, .. }
            | TableConstraint::Unique { columns, .. }
            | TableConstraint::ForeignKey { columns, .. }
            | TableConstraint::Index { columns, .. } => columns,
            TableConstraint::Check { .. } => &[],
        }
    }

    /// Whether the database would hold the same constraint for both.
    ///
    /// The strategy only says what happens to existing rows while the
    /// constraint is being added, and the database keeps no trace of it, so it
    /// is ignored here. Use this instead of `==` to look a constraint up.
    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        self.without_strategy() == other.without_strategy()
    }

    /// This constraint with its strategy reset to the default. See
    /// [`same_as`](Self::same_as).
    #[must_use]
    pub fn without_strategy(&self) -> Cow<'_, Self> {
        match self {
            Self::PrimaryKey {
                auto_increment,
                columns,
                strategy,
            } if !is_default(strategy) => Cow::Owned(Self::PrimaryKey {
                auto_increment: *auto_increment,
                columns: columns.clone(),
                strategy: PrimaryKeyAdditionStrategy::default(),
            }),
            Self::Unique {
                name,
                columns,
                strategy,
            } if !is_default(strategy) => Cow::Owned(Self::Unique {
                name: name.clone(),
                columns: columns.clone(),
                strategy: UniqueConstraintStrategy::default(),
            }),
            Self::ForeignKey {
                name,
                columns,
                ref_table,
                ref_columns,
                on_delete,
                on_update,
                orphan_strategy,
            } if !is_default(orphan_strategy) => Cow::Owned(Self::ForeignKey {
                name: name.clone(),
                columns: columns.clone(),
                ref_table: ref_table.clone(),
                ref_columns: ref_columns.clone(),
                on_delete: on_delete.clone(),
                on_update: on_update.clone(),
                orphan_strategy: ForeignKeyOrphanStrategy::default(),
            }),
            Self::Check {
                name,
                expr,
                strategy,
            } if !is_default(strategy) => Cow::Owned(Self::Check {
                name: name.clone(),
                expr: expr.clone(),
                strategy: CheckViolationStrategy::default(),
            }),
            _ => Cow::Borrowed(self),
        }
    }

    /// Apply a prefix to referenced table names in this constraint.
    /// Only affects `ForeignKey` constraints (which reference other tables).
    pub fn with_prefix(self, prefix: &str) -> Self {
        if prefix.is_empty() {
            return self;
        }
        match self {
            TableConstraint::ForeignKey {
                name,
                columns,
                ref_table,
                ref_columns,
                on_delete,
                on_update,
                orphan_strategy,
            } => TableConstraint::ForeignKey {
                name,
                columns,
                ref_table: ref_table.with_prefix(prefix),
                ref_columns,
                on_delete,
                on_update,
                orphan_strategy,
            },
            // Other constraints don't reference external tables
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::KeepPolicy;
    use rstest::rstest;

    /// Deleting rows must be written down: a file that says nothing keeps them.
    #[test]
    fn only_leaving_the_rows_alone_is_omitted() {
        let unique = |strategy| TableConstraint::Unique {
            name: None,
            columns: vec!["phone".into()],
            strategy,
        };
        let silent = r#"{"type":"unique","columns":["phone"]}"#;
        let keep = UniqueConstraintStrategy::RejectDuplicates;
        assert_eq!(
            serde_json::to_string(&unique(keep.clone())).unwrap(),
            silent
        );
        assert_eq!(
            serde_json::from_str::<TableConstraint>(silent).unwrap(),
            unique(keep)
        );

        let delete = UniqueConstraintStrategy::DeleteDuplicates {
            keep: KeepPolicy::First,
        };
        assert_eq!(
            serde_json::to_string(&unique(delete)).unwrap(),
            r#"{"type":"unique","columns":["phone"],"strategy":{"kind":"delete_duplicates","keep":"first"}}"#
        );
    }

    #[rstest]
    #[case::primary_key(
        r#"{"type":"primary_key","columns":["a"]}"#,
        r#"{"type":"primary_key","columns":["a"],"strategy":{"kind":"delete_duplicates","keep":"last"}}"#,
        r#"{"type":"primary_key","columns":["b"]}"#
    )]
    #[case::unique(
        r#"{"type":"unique","columns":["a"]}"#,
        r#"{"type":"unique","columns":["a"],"strategy":{"kind":"delete_duplicates","keep":"last"}}"#,
        r#"{"type":"unique","columns":["b"]}"#
    )]
    #[case::foreign_key(
        r#"{"type":"foreign_key","columns":["a"],"ref_table":"t","ref_columns":["id"]}"#,
        r#"{"type":"foreign_key","columns":["a"],"ref_table":"t","ref_columns":["id"],"orphan_strategy":{"kind":"delete_orphans"}}"#,
        r#"{"type":"foreign_key","columns":["a"],"ref_table":"t","ref_columns":["id"],"on_delete":"cascade"}"#
    )]
    #[case::check(
        r#"{"type":"check","name":"c","expr":"a > 0"}"#,
        r#"{"type":"check","name":"c","expr":"a > 0","strategy":{"kind":"delete_violating_rows"}}"#,
        r#"{"type":"check","name":"c","expr":"a > 1"}"#
    )]
    fn same_as_ignores_only_the_strategy(
        #[case] plain: &str,
        #[case] with_strategy: &str,
        #[case] different: &str,
    ) {
        let [plain, with_strategy, different] = [plain, with_strategy, different]
            .map(|json| serde_json::from_str::<TableConstraint>(json).unwrap());
        assert_ne!(plain, with_strategy);
        assert!(plain.same_as(&with_strategy));
        assert!(!with_strategy.same_as(&different));

        // The planner asks this of every constraint, so it copies only when it has to.
        assert!(matches!(plain.without_strategy(), Cow::Borrowed(_)));
        assert!(matches!(with_strategy.without_strategy(), Cow::Owned(_)));
    }

    #[test]
    fn test_columns_primary_key() {
        let pk = TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into(), "tenant_id".into()],
            strategy: PrimaryKeyAdditionStrategy::default(),
        };
        assert_eq!(pk.columns().len(), 2);
        assert_eq!(pk.columns()[0], "id");
        assert_eq!(pk.columns()[1], "tenant_id");
    }

    #[test]
    fn test_columns_unique() {
        let unique = TableConstraint::Unique {
            name: Some("uq_email".into()),
            columns: vec!["email".into()],
            strategy: crate::schema::UniqueConstraintStrategy::DeleteDuplicates {
                keep: crate::schema::KeepPolicy::First,
            },
        };
        assert_eq!(unique.columns().len(), 1);
        assert_eq!(unique.columns()[0], "email");
    }

    #[test]
    fn test_columns_foreign_key() {
        let fk = TableConstraint::ForeignKey {
            name: Some("fk_user".into()),
            columns: vec!["user_id".into()],
            ref_table: "users".into(),
            ref_columns: vec!["id".into()],
            on_delete: None,
            on_update: None,
            orphan_strategy: crate::ForeignKeyOrphanStrategy::default(),
        };
        assert_eq!(fk.columns().len(), 1);
        assert_eq!(fk.columns()[0], "user_id");
    }

    #[test]
    fn test_columns_index() {
        let idx = TableConstraint::Index {
            name: Some("ix_created_at".into()),
            columns: vec!["created_at".into()],
        };
        assert_eq!(idx.columns().len(), 1);
        assert_eq!(idx.columns()[0], "created_at");
    }

    #[test]
    fn test_columns_check_returns_empty() {
        let check = TableConstraint::Check {
            name: "check_positive".into(),
            expr: "amount > 0".into(),
            strategy: crate::CheckViolationStrategy::default(),
        };
        assert!(check.columns().is_empty());
    }

    #[test]
    fn test_kind() {
        let constraints = [
            (
                TableConstraint::PrimaryKey {
                    auto_increment: false,
                    columns: vec!["id".into()],
                    strategy: PrimaryKeyAdditionStrategy::default(),
                },
                ConstraintKind::PrimaryKey,
            ),
            (
                TableConstraint::ForeignKey {
                    name: None,
                    columns: vec!["user_id".into()],
                    ref_table: "user".into(),
                    ref_columns: vec!["id".into()],
                    on_delete: None,
                    on_update: None,
                    orphan_strategy: crate::ForeignKeyOrphanStrategy::default(),
                },
                ConstraintKind::ForeignKey,
            ),
            (
                TableConstraint::Unique {
                    name: None,
                    columns: vec!["email".into()],
                    strategy: crate::schema::UniqueConstraintStrategy::DeleteDuplicates {
                        keep: crate::schema::KeepPolicy::First,
                    },
                },
                ConstraintKind::Unique,
            ),
            (
                TableConstraint::Check {
                    name: "check_positive".into(),
                    expr: "amount > 0".into(),
                    strategy: crate::CheckViolationStrategy::default(),
                },
                ConstraintKind::Check,
            ),
            (
                TableConstraint::Index {
                    name: None,
                    columns: vec!["email".into()],
                },
                ConstraintKind::Index,
            ),
        ];

        for (constraint, expected) in constraints {
            assert_eq!(constraint.kind(), expected);
        }
    }

    #[test]
    fn test_with_prefix_foreign_key() {
        let fk = TableConstraint::ForeignKey {
            name: Some("fk_user".into()),
            columns: vec!["user_id".into()],
            ref_table: "users".into(),
            ref_columns: vec!["id".into()],
            on_delete: None,
            on_update: None,
            orphan_strategy: crate::ForeignKeyOrphanStrategy::default(),
        };
        let prefixed = fk.with_prefix("myapp_");
        if let TableConstraint::ForeignKey { ref_table, .. } = prefixed {
            assert_eq!(ref_table.as_str(), "myapp_users");
        } else {
            panic!("Expected ForeignKey");
        }
    }

    #[test]
    fn test_with_prefix_non_fk_unchanged() {
        let pk = TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into()],
            strategy: PrimaryKeyAdditionStrategy::default(),
        };
        let prefixed = pk.clone().with_prefix("myapp_");
        assert_eq!(pk, prefixed);

        let unique = TableConstraint::Unique {
            name: Some("uq_email".into()),
            columns: vec!["email".into()],
            strategy: crate::schema::UniqueConstraintStrategy::DeleteDuplicates {
                keep: crate::schema::KeepPolicy::First,
            },
        };
        let prefixed = unique.clone().with_prefix("myapp_");
        assert_eq!(unique, prefixed);

        let idx = TableConstraint::Index {
            name: Some("ix_created_at".into()),
            columns: vec!["created_at".into()],
        };
        let prefixed = idx.clone().with_prefix("myapp_");
        assert_eq!(idx, prefixed);

        let check = TableConstraint::Check {
            name: "check_positive".into(),
            expr: "amount > 0".into(),
            strategy: crate::CheckViolationStrategy::default(),
        };
        let prefixed = check.clone().with_prefix("myapp_");
        assert_eq!(check, prefixed);
    }

    #[test]
    fn test_with_prefix_empty_prefix() {
        let fk = TableConstraint::ForeignKey {
            name: Some("fk_user".into()),
            columns: vec!["user_id".into()],
            ref_table: "users".into(),
            ref_columns: vec!["id".into()],
            on_delete: None,
            on_update: None,
            orphan_strategy: crate::ForeignKeyOrphanStrategy::default(),
        };
        let prefixed = fk.clone().with_prefix("");
        assert_eq!(fk, prefixed);
    }
}
