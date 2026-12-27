use std::collections::{HashMap, HashSet};

use vespertide_config::SeaOrmConfig;
use vespertide_core::{ColumnDef, ColumnType, ComplexColumnType, TableConstraint, TableDef};

use super::enums::{enum_schema_name, render_enum};
use super::imports::{sanitize_field_name, to_pascal_case};
use super::relations::{
    relation_field_defs_with_schema, render_self_ref_link_helpers, render_self_ref_query_helpers,
};
use super::types::{column_type_supports_eq, format_default_value};
use crate::utils::common::is_jsonb_custom_type;

/// Render a single table into `SeaORM` entity code with schema context, configuration,
/// and module path mappings for correct cross-directory relation paths.
pub fn render_entity_with_config_and_paths(
    table: &TableDef,
    schema: &[TableDef],
    config: &SeaOrmConfig,
    prefix: &str,
    module_paths: &HashMap<String, Vec<String>>,
    crate_prefix: &str,
) -> String {
    let primary_keys = primary_key_columns(table);
    let composite_pk = primary_keys.len() > 1;
    let relation_fields =
        relation_field_defs_with_schema(table, schema, module_paths, crate_prefix);

    // Build sets of columns with single-column unique constraints and indexes
    let unique_columns = crate::constraint_scan::single_column_uniques(&table.constraints);
    let indexed_columns = crate::constraint_scan::single_column_indexes(&table.constraints);

    // Check if any columns use enum types (enums derive Serialize/Deserialize)
    let has_enums = table.columns.iter().any(|c| {
        matches!(
            c.r#type,
            ColumnType::Complex(ComplexColumnType::Enum { .. })
        )
    });

    let mut lines: Vec<String> = Vec::new();
    lines.push("use sea_orm::entity::prelude::*;".into());
    if has_enums {
        lines.push("use serde::{Deserialize, Serialize};".into());
    }
    lines.push(String::new());

    // Generate Enum definitions first. Reuse the already-computed `has_enums`
    // flag: enum-free tables (the common case) skip the `HashSet` allocation
    // and the second column walk entirely. Output is byte-identical — with no
    // enum columns the loop body never fires and no lines are pushed.
    if has_enums {
        let mut processed_enums = HashSet::new();
        for column in &table.columns {
            if let ColumnType::Complex(ComplexColumnType::Enum { name, values }) = &column.r#type {
                // Avoid duplicate enum definitions if multiple columns use the same enum
                if !processed_enums.contains(name) {
                    let schema_name = enum_schema_name(table, name, values, schema, config);
                    render_enum(
                        &mut lines,
                        &table.name,
                        name,
                        values,
                        schema_name.as_deref(),
                        config,
                    );
                    processed_enums.insert(name.clone());
                }
            }
        }
    }

    // Build model derive line with optional extra derives.
    // Float-backed fields (f32/f64) cannot implement Eq, so omit it when present.
    let mut model_derives = vec!["Clone", "Debug", "PartialEq"];
    if table
        .columns
        .iter()
        .all(|column| column_type_supports_eq(&column.r#type))
    {
        model_derives.push("Eq");
    }
    model_derives.push("DeriveEntityModel");
    let extra_model_derives: Vec<&str> = config
        .extra_model_derives()
        .iter()
        .map(std::string::String::as_str)
        .collect();
    model_derives.extend(extra_model_derives);

    // Add table description as doc comment
    if let Some(ref desc) = table.description {
        for line in desc.lines() {
            lines.push(format!("/// {line}"));
        }
    }

    lines.push("#[sea_orm::model]".into());
    lines.push(format!("#[derive({})]", model_derives.join(", ")));
    lines.push(format!(
        "#[sea_orm(table_name = \"{}{}\")]",
        prefix, table.name
    ));
    lines.push("pub struct Model {".into());

    for column in &table.columns {
        render_column(
            &mut lines,
            column,
            &primary_keys,
            composite_pk,
            &unique_columns,
            &indexed_columns,
        );
    }
    lines.extend(relation_fields.lines);

    lines.push("}".into());

    // Indexes (relations expressed as belongs_to fields above)
    lines.push(String::new());
    render_indexes_and_uniques(&mut lines, &table.constraints);

    // Generate vespera::schema_type! macro if enabled
    if config.vespera_schema_type() {
        let pascal_name = to_pascal_case(&table.name);
        let omit = if relation_fields.composite.is_empty() {
            String::new()
        } else {
            let fields = crate::utils::common::join_quoted(&relation_fields.composite);
            format!(", omit = [{fields}]")
        };
        lines.push(format!(
            "vespera::schema_type!(Schema from Model, name = \"{pascal_name}Schema\"{omit});"
        ));
    }

    lines.push("impl ActiveModelBehavior for ActiveModel {}".into());

    let self_ref_links = render_self_ref_link_helpers(table, schema, module_paths, crate_prefix);
    if !self_ref_links.is_empty() {
        lines.push(String::new());
        lines.extend(self_ref_links);
    }

    let self_ref_query_helpers = render_self_ref_query_helpers(table, schema);
    if !self_ref_query_helpers.is_empty() {
        lines.push(String::new());
        lines.extend(self_ref_query_helpers);
    }

    lines.push(String::new());

    lines.join("\n")
}

pub(super) fn render_column(
    lines: &mut Vec<String>,
    column: &ColumnDef,
    primary_keys: &HashSet<&str>,
    composite_pk: bool,
    unique_columns: &HashSet<&str>,
    indexed_columns: &HashSet<&str>,
) {
    let is_pk = primary_keys.contains(column.name.as_str());
    let is_unique = unique_columns.contains(column.name.as_str());
    let is_indexed = indexed_columns.contains(column.name.as_str());
    let has_default = column.default.is_some();

    // Add column comment as doc comment
    if let Some(ref comment) = column.comment {
        for line in comment.lines() {
            lines.push(format!("    /// {line}"));
        }
    }

    // Build attribute parts in a single buffer via the shared `push_attr`
    // helper (comma-separated, no intermediate `Vec<String>`). Output is
    // byte-identical to the previous `Vec<String>` + `.join(", ")`.
    let mut attrs = String::new();

    if is_pk {
        crate::utils::common::push_attr(&mut attrs, "primary_key");
        // Only show auto_increment = false for integer types that support auto_increment
        if composite_pk && column.r#type.supports_auto_increment() {
            crate::utils::common::push_attr(&mut attrs, "auto_increment = false");
        }
    }

    if is_unique && !is_pk {
        // unique is redundant if it's already a primary key
        crate::utils::common::push_attr(&mut attrs, "unique");
    }

    if is_indexed && !is_pk && !is_unique {
        // indexed is redundant if it's already a primary key or unique
        crate::utils::common::push_attr(&mut attrs, "indexed");
    }

    if has_default && let Some(ref default_val) = column.default {
        // Format the default value for SeaORM
        let formatted = format_default_value(default_val, &column.r#type);
        crate::utils::common::push_attr(&mut attrs, &formatted);
    }

    // For custom types, add column_type attribute with the custom type value
    if let ColumnType::Complex(ComplexColumnType::Custom { custom_type }) = &column.r#type {
        crate::utils::common::push_attr(&mut attrs, &format!("column_type = \"{custom_type}\""));
    }

    let field_name = sanitize_field_name(&column.name);
    // Renaming the field detaches it from the column it maps to, so name the
    // column explicitly whenever the two differ.
    if field_name != column.name.as_str() {
        crate::utils::common::push_attr(&mut attrs, &format!("column_name = \"{}\"", column.name));
    }

    // Output attribute if any
    if !attrs.is_empty() {
        lines.push(format!("    #[sea_orm({attrs})]"));
    }

    let ty = match &column.r#type {
        ColumnType::Complex(ComplexColumnType::Enum { name, .. }) => {
            let enum_type = to_pascal_case(name);
            if column.nullable {
                format!("Option<{enum_type}>")
            } else {
                enum_type
            }
        }
        // JSONB custom type should use Json rust type
        ColumnType::Complex(ComplexColumnType::Custom { custom_type })
            if is_jsonb_custom_type(custom_type) =>
        {
            if column.nullable {
                "Option<Json>".to_string()
            } else {
                "Json".to_string()
            }
        }
        _ => column.r#type.to_rust_type(column.nullable),
    };

    lines.push(format!("    pub {field_name}: {ty},"));
}
pub(super) fn primary_key_columns(table: &TableDef) -> HashSet<&str> {
    use vespertide_core::schema::primary_key::PrimaryKeySyntax;

    // Table-level constraints via the shared scan (single source of truth).
    let mut keys = crate::constraint_scan::primary_key_columns(&table.constraints);

    // Then, check inline primary_key on columns
    // This handles cases where primary_key is defined inline but not yet normalized
    for column in &table.columns {
        if let Some(PrimaryKeySyntax::Bool(true) | PrimaryKeySyntax::Object(_)) =
            &column.primary_key
        {
            keys.insert(column.name.as_str());
        }
    }

    keys
}
pub(super) fn render_indexes_and_uniques(lines: &mut Vec<String>, constraints: &[TableConstraint]) {
    // Classify without materializing throwaway `Vec`s: the two flags drive the
    // section headers and the inline `filter_map` loops below iterate the
    // constraints directly. A composite unique is one with more than one column.
    let has_index = constraints
        .iter()
        .any(|c| matches!(c, TableConstraint::Index { .. }));
    let has_composite_unique = constraints
        .iter()
        .any(|c| matches!(c, TableConstraint::Unique { columns, .. } if columns.len() > 1));

    if !has_index && !has_composite_unique {
        return;
    }

    if has_index {
        lines.push("// Index definitions (SeaORM uses Statement builders externally)".into());
        for (name, columns) in constraints.iter().filter_map(|c| match c {
            TableConstraint::Index { name, columns } => Some((name, columns)),
            _ => None,
        }) {
            let cols = vespertide_core::schema::names::join_column_names(columns, ", ");
            let idx_name = name.clone().unwrap_or_else(|| "(unnamed)".to_string());
            lines.push(format!("// {idx_name} on [{cols}]"));
        }
    }

    if has_composite_unique {
        lines.push(String::new());
        lines.push(
            "/// Composite unique constraints — declare in migrations or use Statement builder."
                .into(),
        );
        lines.push("pub const COMPOSITE_UNIQUES: &[&[&str]] = &[".into());
        for (name, columns) in constraints.iter().filter_map(|c| match c {
            TableConstraint::Unique { name, columns, .. } if columns.len() > 1 => {
                Some((name, columns))
            }
            _ => None,
        }) {
            let cols_str = crate::utils::common::join_quoted(columns);
            let comment = name
                .as_deref()
                .map_or_else(String::new, |n| format!(" // {n}"));
            lines.push(format!("    &[{cols_str}],{comment}"));
        }
        lines.push("];".into());
    }
}
