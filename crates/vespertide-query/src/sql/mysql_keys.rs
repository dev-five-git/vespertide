//! `MySQL` cannot index `text` without a length (error 1170), so a `text` column
//! that is part of a key is a `varchar` there. The model keeps saying `text`.
//!
//! The length is the longest the key can hold. A longer value is refused when
//! it is written (error 1406); nothing is cut off.

use vespertide_core::{
    ColumnDef, ColumnType, ComplexColumnType, MigrationAction, SimpleColumnType, TableDef,
};

use super::helpers::build_mysql_modify_column_with;
use super::types::BuiltQuery;
use crate::error::QueryError;

/// Longest key `InnoDB` takes, over all its columns.
const KEY_BYTES: u32 = 3072;
/// `utf8mb4` reserves this much for a character.
const CHARACTER_BYTES: u32 = 4;
/// Room for a column without a length. `uuid` is the widest of them.
const FIXED_BYTES: u32 = 16;

/// An action as `MySQL` has to run it.
pub(super) struct Adapted {
    /// Statements that give columns their length before the action adds a key.
    pub before: Vec<BuiltQuery>,
    pub action: MigrationAction,
    pub schema: Vec<TableDef>,
}

/// Rewrites an action on an existing table that has `text` in a key. `None` when
/// the action can run as it is.
pub(super) fn adapt(
    action: &MigrationAction,
    schema: &[TableDef],
) -> Result<Option<Adapted>, QueryError> {
    let name = action.table_name();
    let Some(index) = schema.iter().position(|it| Some(it.name.as_str()) == name) else {
        return Ok(None);
    };
    let table = &schema[index];
    let next = table_after(table, action);
    let (current, planned) = (stored_columns(table), stored_columns(&next));
    if current == table.columns && planned == next.columns {
        return Ok(None);
    }

    let mut adapted = Adapted {
        before: Vec::new(),
        action: action.clone(),
        schema: schema.to_vec(),
    };
    if let MigrationAction::ModifyColumnType {
        column, new_type, ..
    } = &mut adapted.action
    {
        // The statement that changes the type gives the length as well.
        for changed in planned.into_iter().filter(|it| it.name == *column) {
            *new_type = changed.r#type;
        }
        adapted.schema[index].columns = current;
        return Ok(Some(adapted));
    }
    adapted.schema[index].columns = planned;
    for (old, new) in current.iter().zip(&adapted.schema[index].columns) {
        if old != new {
            adapted.before.push(build_mysql_modify_column_with(
                &table.name,
                &new.name,
                &adapted.schema,
                "MySQL requires current schema information to add a key",
                |_| {},
            )?);
        }
    }
    Ok(Some(adapted))
}

/// `table` with the keys and the type `action` is about to give it.
fn table_after(table: &TableDef, action: &MigrationAction) -> TableDef {
    let mut next = table.clone();
    match action {
        MigrationAction::AddConstraint { constraint, .. } => {
            next.constraints.push(constraint.clone());
        }
        MigrationAction::ReplaceConstraint { from, to, .. } => {
            next.constraints.retain(|it| !it.same_as(from));
            next.constraints.push(to.clone());
        }
        MigrationAction::ModifyColumnType {
            column, new_type, ..
        } => {
            for changed in next.columns.iter_mut().filter(|it| it.name == *column) {
                changed.r#type = new_type.clone();
            }
        }
        _ => {}
    }
    next
}

/// The columns of `table` in the types `MySQL` stores them in.
pub(super) fn stored_columns(table: &TableDef) -> Vec<ColumnDef> {
    let mut stored = table.columns.clone();
    // A table that does not normalize is reported where its SQL is built.
    let Ok(normalized) = table.normalize() else {
        return stored;
    };
    for constraint in &normalized.constraints {
        let key = constraint.columns();
        let keyed = || table.columns.iter().filter(|it| key.contains(&it.name));
        let texts = keyed().map(|it| u32::from(is_text(&it.r#type))).sum();
        let others = keyed().map(|it| key_bytes(&it.r#type)).sum();
        let bytes = KEY_BYTES.saturating_sub(others);
        let Some(longest) = (bytes / CHARACTER_BYTES).checked_div(texts) else {
            continue;
        };
        for (column, declared) in stored.iter_mut().zip(&table.columns) {
            if !is_text(&declared.r#type) || !key.contains(&declared.name) {
                continue;
            }
            // A column in several keys has to fit the tightest one.
            let length = match &column.r#type {
                ColumnType::Complex(ComplexColumnType::Varchar { length }) => longest.min(*length),
                _ => longest,
            };
            column.r#type = ColumnType::Complex(ComplexColumnType::Varchar { length });
        }
    }
    stored
}

/// Whether `MySQL` stores the type as `text`.
fn is_text(column_type: &ColumnType) -> bool {
    matches!(
        column_type,
        ColumnType::Simple(
            SimpleColumnType::Text
                | SimpleColumnType::Interval
                | SimpleColumnType::Inet
                | SimpleColumnType::Cidr
                | SimpleColumnType::Macaddr
                | SimpleColumnType::Xml
        )
    )
}

/// What a column takes of a key. `text` shares what the others leave.
fn key_bytes(column_type: &ColumnType) -> u32 {
    match column_type {
        ColumnType::Complex(
            ComplexColumnType::Varchar { length } | ComplexColumnType::Char { length },
        ) => length.saturating_mul(CHARACTER_BYTES),
        text if is_text(text) => 0,
        _ => FIXED_BYTES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{DatabaseBackend, build_action_queries};
    use rstest::rstest;
    use serde_json::{Value, json};

    fn run(action: Value, schema: &[TableDef]) -> Vec<String> {
        let action: MigrationAction = serde_json::from_value(action).unwrap();
        let queries = build_action_queries(DatabaseBackend::MySql, &action, schema).unwrap();
        queries
            .iter()
            .map(|it| it.build(DatabaseBackend::MySql))
            .collect()
    }

    fn varchar(length: u32) -> ColumnType {
        ColumnType::Complex(ComplexColumnType::Varchar { length })
    }

    /// `item` with a column of every kind a key can mix, and `constraints`.
    fn item(constraints: &Value) -> TableDef {
        serde_json::from_value(json!({
            "name": "item",
            "columns": [
                { "name": "id", "type": "uuid", "nullable": false },
                { "name": "code", "type": "text", "nullable": false, "default": "" },
                { "name": "name", "type": "text", "nullable": true },
                { "name": "kind", "type": { "kind": "varchar", "length": 68 }, "nullable": false }
            ],
            "constraints": constraints
        }))
        .unwrap()
    }

    fn unique(columns: &[&str]) -> Value {
        json!({ "type": "unique", "columns": columns })
    }

    #[rstest]
    #[case::alone(json!([unique(&["code"])]), 768)]
    #[case::beside_a_uuid(json!([unique(&["id", "code"])]), 764)]
    #[case::beside_a_varchar(json!([unique(&["kind", "code"])]), 700)]
    #[case::beside_a_text(json!([unique(&["code", "name"])]), 384)]
    #[case::in_two_keys(json!([unique(&["code", "name"]), { "type": "index", "columns": ["code"] }]), 384)]
    #[case::in_two_keys_the_other_way(json!([{ "type": "index", "columns": ["code"] }, unique(&["code", "name"])]), 384)]
    fn a_text_column_fills_its_key(#[case] constraints: Value, #[case] length: u32) {
        let table = item(&constraints);
        assert_eq!(stored_columns(&table)[1].r#type, varchar(length));
        assert_eq!(stored_columns(&table)[0], table.columns[0]);
        assert_eq!(stored_columns(&table)[3], table.columns[3]);
    }

    #[test]
    fn a_text_column_outside_keys_stays_text() {
        let key = json!([
            { "type": "primary_key", "columns": ["id"] },
            { "type": "check", "name": "named", "expr": "code <> ''" }
        ]);
        let table = item(&key);
        assert_eq!(stored_columns(&table), table.columns);
    }

    #[test]
    fn a_table_that_does_not_normalize_is_left_alone() {
        let mut table = item(&json!([unique(&["code"])]));
        table.columns[1].index = Some(vespertide_core::StrOrBoolOrArray::Array(vec![
            "same".into(),
            "same".into(),
        ]));
        assert_eq!(stored_columns(&table), table.columns);
    }

    #[test]
    fn a_new_table_gets_the_lengths() {
        let table = item(&json!([unique(&["code"])]));
        let create = json!({
            "type": "create_table", "table": "item",
            "columns": table.columns, "constraints": table.constraints
        });
        let sql = run(create, &[]);
        assert!(sql[0].contains("`code` varchar(768) NOT NULL"), "{sql:?}");
        assert!(sql[0].contains("`name` text"), "{sql:?}");
    }

    #[test]
    fn a_new_key_gives_the_length_first() {
        let add =
            json!({ "type": "add_constraint", "table": "item", "constraint": unique(&["code"]) });
        let sql = run(add, &[item(&json!([]))]);
        assert_eq!(
            sql,
            [
                "ALTER TABLE `item` MODIFY COLUMN `code` varchar(768) NOT NULL DEFAULT ('')",
                "CREATE UNIQUE INDEX `uq_item__code` ON `item` (`code`)"
            ]
        );
    }

    #[test]
    fn a_replaced_key_only_changes_what_differs() {
        let replace = json!({
            "type": "replace_constraint", "table": "item",
            "from": unique(&["code"]), "to": unique(&["id", "code"])
        });
        let sql = run(replace, &[item(&json!([unique(&["code"])]))]);
        assert!(sql[0].contains("`code` varchar(764)"), "{sql:?}");
        assert_eq!(
            sql.iter().filter(|it| it.contains("MODIFY")).count(),
            1,
            "{sql:?}"
        );
    }

    #[test]
    fn a_keyed_column_keeps_its_length_when_it_changes() {
        let schema = [item(&json!([unique(&["code"])]))];
        let nullable = json!({
            "type": "modify_column_nullable", "table": "item", "column": "code",
            "nullable": true, "fill_with": null
        });
        assert_eq!(
            run(nullable, &schema),
            ["ALTER TABLE `item` MODIFY COLUMN `code` varchar(768) DEFAULT ('')"]
        );
    }

    #[test]
    fn a_keyed_column_that_becomes_text_gets_a_length() {
        let schema = [item(&json!([unique(&["kind"])]))];
        let text = json!({ "type": "modify_column_type", "table": "item", "column": "kind", "new_type": "text" });
        assert_eq!(
            run(text, &schema),
            ["ALTER TABLE `item` MODIFY COLUMN `kind` varchar(768) NOT NULL"]
        );
    }
}
