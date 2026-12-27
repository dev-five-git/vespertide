//! Reverse-relation rendering (`has_one` / `has_many` / M2M via junction).
//!
//! For every table that references the current table by FK, decide whether
//! it produces a `has_one`, `has_many`, or `has_many ... via` relation, and
//! emit the corresponding `SeaORM` attribute and field.

use std::collections::{BTreeMap, HashMap, HashSet};

use vespertide_core::{TableConstraint, TableDef};
use vespertide_naming::seaorm_module_name;

use super::super::imports::{
    resolve_relation_entity_module_path, sanitize_field_name, sanitize_type_name, to_pascal_case,
    to_snake_case, unique_name,
};
use super::super::render::primary_key_columns;
use super::foreign_key_relation_names;
use super::naming::{
    field_name_part, generate_relation_enum_name, plural_field_name, pluralize,
    unique_relation_enum_name,
};
use crate::constraint_scan::{junction_targets, single_column_uniques};

/// Information about a reverse relation to be generated.
struct ReverseRelation {
    /// Target entity name (the table that has FK to current table)
    target_entity: String,
    /// Whether it's `has_one` (true) or `has_many` (false)
    is_one_to_one: bool,
    /// Base field name before uniquification
    field_base: String,
    /// Base `relation_enum` name (from FK columns)
    base_relation_enum: String,
    /// Source table name (for disambiguation)
    source_table: String,
    /// Whether the source table has multiple FKs to current table
    has_multiple_fks: bool,
    /// Optional via clause for M2M relations
    via: Option<String>,
    /// Optional `via_rel` clause for reverse diamond relations
    via_rel: Option<String>,
    /// Whether this is a M2M relation (through junction table)
    is_m2m: bool,
}

/// Collect target entities from reverse relations (for counting across all relations).
pub(super) fn collect_reverse_relation_targets(
    table: &TableDef,
    schema: &[TableDef],
) -> Vec<String> {
    let mut targets = Vec::new();

    for other_table in schema {
        if other_table.name == table.name {
            continue;
        }

        // Get PK columns for junction table detection
        let other_pk = primary_key_columns(other_table);

        // Check if this is a junction table
        if let Some(m2m_targets) =
            collect_many_to_many_targets(table, other_table, &other_pk, schema)
        {
            targets.extend(m2m_targets);
            continue;
        }

        // Check for direct FK to this table
        for constraint in &other_table.constraints {
            if let TableConstraint::ForeignKey { ref_table, .. } = constraint
                && ref_table == &table.name
            {
                targets.push(other_table.name.to_string());
            }
        }
    }

    targets
}

/// Collect target entities from a junction table for M2M relations: the
/// junction itself, then every linked table `schema` knows.
fn collect_many_to_many_targets(
    current_table: &TableDef,
    junction_table: &TableDef,
    junction_pk: &HashSet<&str>,
    schema: &[TableDef],
) -> Option<Vec<String>> {
    let m2m = junction_targets(current_table, junction_table, junction_pk)?;
    let mut targets = vec![junction_table.name.to_string()];
    targets.extend(
        m2m.into_iter()
            .filter(|target| schema.iter().any(|t| &t.name == *target))
            .map(ToString::to_string),
    );
    Some(targets)
}

/// Generate reverse relation fields (`has_one/has_many`) for tables that reference this table.
pub(super) fn reverse_relation_field_defs(
    table: &TableDef,
    schema: &[TableDef],
    used: &mut HashSet<String>,
    entity_count: &BTreeMap<String, usize>,
    used_relation_enums: &mut HashSet<String>,
    module_paths: &HashMap<String, Vec<String>>,
    crate_prefix: &str,
) -> Vec<String> {
    reverse_relation_field_defs_inner(ReverseRelationFieldCtx {
        table,
        schema,
        used,
        entity_count,
        used_relation_enums,
        module_paths,
        crate_prefix,
    })
}

struct ReverseRelationFieldCtx<'a> {
    table: &'a TableDef,
    schema: &'a [TableDef],
    used: &'a mut HashSet<String>,
    entity_count: &'a BTreeMap<String, usize>,
    used_relation_enums: &'a mut HashSet<String>,
    module_paths: &'a HashMap<String, Vec<String>>,
    crate_prefix: &'a str,
}

fn reverse_relation_field_defs_inner(ctx: ReverseRelationFieldCtx<'_>) -> Vec<String> {
    let ReverseRelationFieldCtx {
        table,
        schema,
        used,
        entity_count,
        used_relation_enums,
        module_paths,
        crate_prefix,
    } = ctx;
    // First pass: collect all reverse relations
    let mut relations: Vec<ReverseRelation> = Vec::new();

    // Count how many FKs from each table reference this table
    let mut fk_count_per_table: HashMap<&str, usize> = HashMap::new();
    for other_table in schema {
        if other_table.name == table.name {
            continue;
        }
        for constraint in &other_table.constraints {
            if let TableConstraint::ForeignKey { ref_table, .. } = constraint
                && ref_table == &table.name
            {
                *fk_count_per_table
                    .entry(other_table.name.as_str())
                    .or_insert(0) += 1;
            }
        }
    }

    // Collect all relations from all tables
    for other_table in schema {
        if other_table.name == table.name {
            continue;
        }

        // Get PK and unique columns for the other table
        let other_pk = primary_key_columns(other_table);
        let other_unique = single_column_uniques(&other_table.constraints);

        // Check if this is a junction table (composite PK with multiple FKs)
        if let Some(m2m_relations) =
            collect_many_to_many_relations(table, other_table, &other_pk, schema)
        {
            relations.extend(m2m_relations);
            continue;
        }

        // The other table names its own keys. Worked out only when needed.
        let mut relation_names: Option<Vec<String>> = None;
        let foreign_keys = other_table
            .constraints
            .iter()
            .filter(|constraint| matches!(constraint, TableConstraint::ForeignKey { .. }));
        for (fk_index, constraint) in foreign_keys.enumerate() {
            if let TableConstraint::ForeignKey {
                columns, ref_table, ..
            } = constraint
            {
                // Check if this FK references our table
                if ref_table == &table.name {
                    // Determine if it's has_one or has_many
                    let references_one = if columns.len() == 1 {
                        let col = &columns[0];
                        let is_sole_pk = other_pk.len() == 1 && other_pk.contains(col.as_str());
                        let is_unique = other_unique.contains(col.as_str());
                        is_sole_pk || is_unique
                    } else {
                        columns.len() == other_pk.len()
                            && columns.iter().all(|c| other_pk.contains(c.as_str()))
                    };

                    let has_multiple_fks = fk_count_per_table
                        .get(other_table.name.as_str())
                        .is_some_and(|count| *count > 1);
                    // SeaORM resolves an ambiguous reverse relation through
                    // `via_rel`, which only `has_many` honours: on `has_one` it is
                    // silently ignored and the code does not compile (#220). The
                    // UNIQUE still guarantees at most one row.
                    let is_ambiguous = has_multiple_fks
                        || entity_count
                            .get(other_table.name.as_str())
                            .is_some_and(|count| *count > 1);
                    let is_one_to_one = references_one && !is_ambiguous;
                    let via_rel = is_ambiguous.then(|| {
                        relation_names
                            .get_or_insert_with(|| foreign_key_relation_names(other_table, schema))
                            [fk_index]
                            .clone()
                    });

                    // Generate base field name
                    let base_relation_enum = generate_relation_enum_name(columns);
                    let field_base = if has_multiple_fks {
                        format!(
                            "{}_{}",
                            field_name_part(&to_snake_case(&base_relation_enum)),
                            pluralize(&field_name_part(&other_table.name))
                        )
                    } else if is_one_to_one {
                        sanitize_field_name(&other_table.name)
                    } else {
                        plural_field_name(&other_table.name)
                    };

                    relations.push(ReverseRelation {
                        target_entity: other_table.name.to_string(),
                        is_one_to_one,
                        field_base,
                        base_relation_enum,
                        source_table: other_table.name.to_string(),
                        has_multiple_fks,
                        via: None,
                        via_rel,
                        is_m2m: false,
                    });
                }
            }
        }
    }

    // Second pass: generate output with relation_enum when needed
    let mut out = Vec::new();

    for rel in relations {
        let relation_type = if rel.is_one_to_one {
            "has_one"
        } else {
            "has_many"
        };
        let rust_type = if rel.is_one_to_one {
            "HasOne"
        } else {
            "HasMany"
        };
        let field_name = unique_name(&rel.field_base, used);

        // Determine if we need relation_enum:
        // 1. Multiple FKs from same source table, OR
        // 2. Multiple relations targeting the same entity (across ALL relations including forward)
        let needs_relation_enum = rel.has_multiple_fks
            || entity_count
                .get(rel.target_entity.as_str())
                .is_some_and(|c| *c > 1);

        let attr = if needs_relation_enum {
            let preferred_relation_enum_name = if rel.is_m2m {
                // M2M: use {Target}Via{Junction} pattern directly
                // e.g., "MediaViaUserMediaRole"
                rel.base_relation_enum.clone()
            } else {
                let via_value = rel.via.as_ref().unwrap_or(&rel.source_table);
                // Direct: use via table name, fall back to FK-based on collision
                let base_enum = sanitize_type_name(&to_pascal_case(via_value));
                if used_relation_enums.contains(&base_enum) {
                    rel.base_relation_enum.clone()
                } else {
                    base_enum
                }
            };
            let relation_enum_name = unique_relation_enum_name(
                preferred_relation_enum_name,
                &rel.source_table,
                &rel.base_relation_enum,
                used_relation_enums,
            );
            used_relation_enums.insert(relation_enum_name.clone());

            if let Some(via_rel) = &rel.via_rel {
                format!(
                    "    #[sea_orm({relation_type}, relation_enum = \"{relation_enum_name}\", via_rel = \"{via_rel}\")]"
                )
            } else if let Some(via) = &rel.via {
                let via = seaorm_module_name(via);
                format!(
                    "    #[sea_orm({relation_type}, relation_enum = \"{relation_enum_name}\", via = \"{via}\")]"
                )
            } else {
                format!("    #[sea_orm({relation_type}, relation_enum = \"{relation_enum_name}\")]")
            }
        } else if let Some(via) = &rel.via {
            // No ambiguity - just via without relation_enum
            let via = seaorm_module_name(via);
            format!("    #[sea_orm({relation_type}, via = \"{via}\")]")
        } else {
            format!("    #[sea_orm({relation_type})]")
        };

        out.push(attr);
        let entity_path = resolve_relation_entity_module_path(
            &table.name,
            &rel.target_entity,
            module_paths,
            crate_prefix,
        );
        out.push(format!(
            "    pub {field_name}: {rust_type}<{entity_path}::Entity>,"
        ));
    }

    out
}

/// Collect many-to-many relations from a junction table.
/// Returns Some(relations) if it's a junction table that links current table to other tables,
/// or None if it's not a junction table.
fn collect_many_to_many_relations(
    current_table: &TableDef,
    junction_table: &TableDef,
    junction_pk: &HashSet<&str>,
    schema: &[TableDef],
) -> Option<Vec<ReverseRelation>> {
    let m2m = junction_targets(current_table, junction_table, junction_pk)?;
    // Every FK points back at the current table: a self-relation, not an M2M
    // junction linking two distinct tables.
    if m2m.is_empty() {
        return None;
    }

    let mut relations = Vec::new();

    // First, add has_many to the junction table itself (direct relation, not M2M)
    let junction_pascal = to_pascal_case(&junction_table.name);
    let junction_base = plural_field_name(&junction_table.name);
    relations.push(ReverseRelation {
        target_entity: junction_table.name.to_string(),
        is_one_to_one: false,
        field_base: junction_base,
        base_relation_enum: sanitize_type_name(&junction_pascal),
        source_table: junction_table.name.to_string(),
        has_multiple_fks: false,
        via: None,
        via_rel: None,
        is_m2m: false,
    });

    // Then add has_many with via for the target tables (M2M relations)
    for ref_table in m2m {
        let target_exists = schema.iter().any(|t| &t.name == ref_table);
        if !target_exists {
            continue;
        }

        let field_base = format!(
            "{}_via_{}",
            pluralize(&field_name_part(ref_table)),
            field_name_part(&junction_table.name)
        );
        // `junction_pascal` is loop-invariant: computed once above rather than
        // re-derived per target table.
        let base_relation_enum = sanitize_type_name(&format!(
            "{}Via{}",
            to_pascal_case(ref_table),
            junction_pascal
        ));

        relations.push(ReverseRelation {
            target_entity: ref_table.to_string(),
            is_one_to_one: false,
            field_base,
            base_relation_enum,
            source_table: junction_table.name.to_string(),
            has_multiple_fks: false,
            via: Some(junction_table.name.to_string()),
            via_rel: None,
            is_m2m: true,
        });
    }

    Some(relations)
}
