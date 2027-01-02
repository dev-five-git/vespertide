use vespertide_core::{TableConstraint, TableDef};

use crate::sql::DatabaseBackend;
use crate::sql::remove_constraint::build_remove_constraint;
use crate::sql::types::BuiltQuery;

/// Drops what would keep `MySQL` from dropping `column`, or outlive it.
///
/// `PostgreSQL` drops every constraint on the column along with it. `MySQL`
/// refuses while a foreign key (error 1828) or a check (error 3959) uses the
/// column, and narrows a key over several columns to the ones that are left,
/// which would then refuse rows that were fine before. Plain indexes may narrow:
/// they refuse nothing, and a foreign key on another column can depend on one.
pub(super) fn build_drop_constraints(table: &TableDef, column: &str) -> Vec<BuiltQuery> {
    let blocking = |constraint: &&TableConstraint| match constraint {
        TableConstraint::Check { expr, .. } => mentions(expr, column),
        TableConstraint::ForeignKey { columns, .. } => columns.iter().any(|it| it == column),
        TableConstraint::PrimaryKey { columns, .. } | TableConstraint::Unique { columns, .. } => {
            columns.len() > 1 && columns.iter().any(|it| it == column)
        }
        _ => false,
    };
    // A foreign key needs its index, so foreign keys go first.
    let (foreign, others): (Vec<_>, Vec<_>) = table
        .constraints
        .iter()
        .filter(blocking)
        .partition(|it| matches!(it, TableConstraint::ForeignKey { .. }));
    foreign
        .into_iter()
        .chain(others)
        .flat_map(|it| build_remove_constraint(DatabaseBackend::MySql, &table.name, it, &[], &[]))
        .flatten()
        .collect()
}

/// Whether `expr` names `column` outside of its text literals.
fn mentions(expr: &str, column: &str) -> bool {
    expr.split('\'').step_by(2).any(|code| {
        code.split(|it: char| !it.is_alphanumeric() && it != '_')
            .any(|word| word.eq_ignore_ascii_case(column))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use serde_json::{Value, json};

    #[rstest]
    #[case::foreign_key(
        json!({ "type": "foreign_key", "columns": ["owner"], "ref_table": "user", "ref_columns": ["id"] }),
        &["ALTER TABLE `item` DROP FOREIGN KEY `fk_item__owner`"]
    )]
    #[case::other_foreign_key(
        json!({ "type": "foreign_key", "columns": ["other"], "ref_table": "user", "ref_columns": ["id"] }),
        &[]
    )]
    #[case::unique_over_several(
        json!({ "type": "unique", "columns": ["name", "owner"] }),
        &["ALTER TABLE `item` DROP INDEX `uq_item__name_owner`"]
    )]
    #[case::unique_alone(json!({ "type": "unique", "columns": ["owner"] }), &[])]
    #[case::other_unique(json!({ "type": "unique", "columns": ["name", "other"] }), &[])]
    #[case::primary_key_over_several(
        json!({ "type": "primary_key", "columns": ["owner", "name"] }),
        &["ALTER TABLE `item` DROP PRIMARY KEY"]
    )]
    #[case::index(json!({ "type": "index", "columns": ["name", "owner"] }), &[])]
    #[case::check(
        json!({ "type": "check", "name": "owned", "expr": "\"OWNER\" > 0" }),
        &["ALTER TABLE `item` DROP CHECK `owned`"]
    )]
    #[case::check_on_a_longer_name(
        json!({ "type": "check", "name": "owned", "expr": "owner_id > 0" }),
        &[]
    )]
    #[case::check_with_the_name_as_text(
        json!({ "type": "check", "name": "owned", "expr": "role <> 'owner'" }),
        &[]
    )]
    fn only_what_blocks_the_column_goes(#[case] constraint: Value, #[case] expected: &[&str]) {
        let table = json!({ "name": "item", "columns": [], "constraints": [constraint] });
        let table: TableDef = serde_json::from_value(table).unwrap();
        let queries = build_drop_constraints(&table, "owner");
        let sql: Vec<String> = queries
            .iter()
            .map(|it| it.build(DatabaseBackend::MySql))
            .collect();
        assert_eq!(sql, expected);
    }

    #[test]
    fn foreign_keys_go_before_the_index_they_use() {
        let table = json!({ "name": "item", "columns": [], "constraints": [
            { "type": "unique", "columns": ["owner", "name"] },
            { "type": "foreign_key", "columns": ["owner"], "ref_table": "user", "ref_columns": ["id"] }
        ] });
        let table: TableDef = serde_json::from_value(table).unwrap();
        let first = build_drop_constraints(&table, "owner")[0].build(DatabaseBackend::MySql);
        assert!(first.contains("DROP FOREIGN KEY"), "{first}");
    }
}
