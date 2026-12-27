//! `SeaORM` relation rendering.
//!
//! Splits across four sub-modules:
//!
//! - [`fk_resolve`]: FK→FK chain resolution so relations always render against
//!   the ultimate target table, not an intermediate pass-through.
//! - [`naming`]: Pure naming helpers — relation-enum disambiguation, field-name
//!   inference, pluralization, FK attribute rendering.
//! - [`self_ref`]: Self-referencing junction tables (`Linked` impls +
//!   `find_*` query helpers).
//! - [`reverse`]: `has_one` / `has_many` / M2M-via reverse relation rendering.
//!
//! This module owns the forward (`belongs_to`) relation rendering entry point
//! and re-exports the items needed by `seaorm::render` and the test glob in
//! `seaorm::mod`. Items in sub-modules that need cross-`seaorm` visibility
//! are scoped with `pub(in crate::seaorm)`, preserving the visibility
//! envelope of the pre-split `relations.rs` where every public item was
//! `pub(super)` from `seaorm`.

use std::collections::{BTreeMap, HashMap, HashSet};

use vespertide_core::TableDef;

use super::imports::{
    resolve_relation_entity_module_path, sanitize_field_name, sanitize_type_name, to_pascal_case,
    unique_name,
};

mod fk_resolve;
mod naming;
mod reverse;
mod self_ref;

use fk_resolve::{ForwardRelationResolution, resolve_table_fks_pure};
use naming::fk_attr_value;
use reverse::{collect_reverse_relation_targets, reverse_relation_field_defs};

// The `pub(in crate::seaorm) use` form simultaneously binds the items in this
// module's scope (so `relation_field_defs_with_schema` can call them
// unqualified) AND re-exports them at the `relations` namespace, satisfying
// the test glob `#[cfg(test)] use relations::*;` in `seaorm/mod.rs` and the
// explicit `use super::relations::{...}` in `seaorm/render.rs`.
pub(in crate::seaorm) use naming::{generate_relation_enum_name, infer_field_name_from_fk_column};
pub(in crate::seaorm) use self_ref::{render_self_ref_link_helpers, render_self_ref_query_helpers};

// Additional helpers that only the seaorm-level test glob consumes; gated
// with `cfg(test)` so production builds don't carry unused re-exports.
#[cfg(test)]
pub(in crate::seaorm) use fk_resolve::resolve_fk_target;
#[cfg(test)]
pub(in crate::seaorm) use naming::{pluralize, unique_relation_enum_name};
#[cfg(test)]
pub(in crate::seaorm) use self_ref::resolve_self_ref_link_module_path;

/// The relation fields of one entity.
#[derive(Default)]
pub(in crate::seaorm) struct RelationFields {
    /// Attribute and field lines, in declaration order.
    pub(in crate::seaorm) lines: Vec<String>,
    /// Fields that follow a composite foreign key. vespera's `schema_type!`
    /// refuses to load them, so the schema has to omit them. Reverse relations
    /// never land here: it leaves `HasMany` out to begin with, and loads
    /// `HasOne` through `find_related`, which takes any key.
    pub(in crate::seaorm) composite: Vec<String>,
}

/// How many relations of `table`, in either direction, end at each entity.
fn count_target_entities(
    table: &TableDef,
    forward_relations: &[ForwardRelationResolution<'_>],
    schema: &[TableDef],
) -> BTreeMap<String, usize> {
    let mut entity_count = BTreeMap::new();
    for target in forward_relations
        .iter()
        .map(|relation| relation.resolved_table.to_string())
        .chain(collect_reverse_relation_targets(table, schema))
    {
        *entity_count.entry(target).or_insert(0) += 1;
    }
    entity_count
}

/// The `relation_enum` of each foreign key of `table`, in declaration order;
/// `None` where the default name is not ambiguous.
///
/// The other side of a relation points at these names (`via_rel`,
/// `Relation::X`), so this is the only place that makes them up.
fn name_forward_relations(
    table: &TableDef,
    forward_relations: &[ForwardRelationResolution<'_>],
    entity_count: &BTreeMap<String, usize>,
) -> Vec<Option<String>> {
    let mut used: HashSet<String> = HashSet::new();
    forward_relations
        .iter()
        .map(|relation| {
            // Counts both directions, so two keys to one table are in it too.
            if entity_count.get(relation.resolved_table).copied() < Some(2) {
                return None;
            }
            let base = generate_relation_enum_name(relation.columns);
            let mut name = base.clone();
            let mut index = 1;
            while !used.insert(name.clone()) {
                let suffix = sanitize_type_name(&to_pascal_case(&table.name));
                name = if index == 1 {
                    format!("{base}{suffix}")
                } else {
                    format!("{base}{suffix}{index}")
                };
                index += 1;
            }
            Some(name)
        })
        .collect()
}

/// The names the foreign keys of `table` go by in its own entity.
pub(super) fn foreign_key_relation_names(table: &TableDef, schema: &[TableDef]) -> Vec<String> {
    let forward_relations = resolve_table_fks_pure(table, schema);
    let entity_count = count_target_entities(table, &forward_relations, schema);
    name_forward_relations(table, &forward_relations, &entity_count)
        .into_iter()
        .zip(&forward_relations)
        .map(|(name, relation)| {
            name.unwrap_or_else(|| generate_relation_enum_name(relation.columns))
        })
        .collect()
}

pub(in crate::seaorm) fn relation_field_defs_with_schema(
    table: &TableDef,
    schema: &[TableDef],
    module_paths: &HashMap<String, Vec<String>>,
    crate_prefix: &str,
) -> RelationFields {
    let mut out = RelationFields::default();
    // Relation field names are derived from column and table names, so they can
    // land on a name a column already took. Claiming every column up front makes
    // the relation take the numbered variant instead of redeclaring the field.
    let mut used: HashSet<String> = table
        .columns
        .iter()
        .map(|column| sanitize_field_name(&column.name))
        .collect();
    let forward_relations = resolve_table_fks_pure(table, schema);
    let entity_count = count_target_entities(table, &forward_relations, schema);
    let relation_enums = name_forward_relations(table, &forward_relations, &entity_count);
    for (relation, relation_enum) in forward_relations.iter().zip(&relation_enums) {
        let columns = relation.columns;
        let resolved_table = relation.resolved_table;
        let resolved_columns = &relation.resolved_columns;

        let from = fk_attr_value(columns);
        let to = fk_attr_value(resolved_columns);

        // Inference works on the database names, so it gets the referenced
        // column rather than the escaped field name `to` carries.
        let field_base = if columns.len() == 1 {
            let referenced = resolved_columns.first().map_or("", AsRef::as_ref);
            infer_field_name_from_fk_column(&columns[0], resolved_table, referenced)
        } else {
            sanitize_field_name(resolved_table)
        };

        let field_name = unique_name(&field_base, &mut used);

        let attr = if let Some(relation_enum_name) = relation_enum {
            format!(
                "    #[sea_orm(belongs_to, relation_enum = \"{relation_enum_name}\", from = \"{from}\", to = \"{to}\")]"
            )
        } else {
            format!("    #[sea_orm(belongs_to, from = \"{from}\", to = \"{to}\")]")
        };

        out.lines.push(attr);
        let entity_path = resolve_relation_entity_module_path(
            &table.name,
            resolved_table,
            module_paths,
            crate_prefix,
        );
        out.lines.push(format!(
            "    pub {field_name}: HasOne<{entity_path}::Entity>,"
        ));
        if columns.len() > 1 {
            out.composite.push(field_name);
        }
    }

    let mut used_relation_enums = relation_enums.into_iter().flatten().collect();
    let reverse_relations = reverse_relation_field_defs(
        table,
        schema,
        &mut used,
        &entity_count,
        &mut used_relation_enums,
        module_paths,
        crate_prefix,
    );
    out.lines.extend(reverse_relations);

    out
}
