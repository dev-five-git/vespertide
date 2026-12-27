//! What the export has to add for vespera to accept it (#223).

use rstest::rstest;
use vespertide_config::SeaOrmConfig;
use vespertide_core::{
    ColumnType, ComplexColumnType, EnumValues, NumValue, SimpleColumnType, TableDef,
};

use crate::seaorm::{SeaOrmExporterWithConfig, render_entity_with_schema};
use crate::tests::fixtures::{col, fk, pk, simple, string_enum};

fn integer_enum(name: &str, values: &[(&str, i64)]) -> ColumnType {
    ColumnType::Complex(ComplexColumnType::Enum {
        name: name.into(),
        values: EnumValues::Integer(
            values
                .iter()
                .map(|(name, value)| NumValue {
                    name: (*name).into(),
                    value: *value,
                })
                .collect(),
        ),
    })
}

fn table(name: &str, kinds: Vec<ColumnType>) -> TableDef {
    let mut columns = vec![simple("id", SimpleColumnType::Integer)];
    columns.extend(
        kinds
            .into_iter()
            .enumerate()
            .map(|(index, kind)| col(&format!("kind_{index}"), kind)),
    );
    TableDef {
        name: name.into(),
        description: None,
        columns,
        constraints: vec![pk(&["id"])],
    }
}

/// Only an enum vespera would refuse is named after its table: one whose Rust
/// name another table declares with a different definition. String enums always
/// differ, since the definition carries the table's own `enum_name`.
#[rstest]
#[case::same_string_values(string_enum("role", &["a"]), string_enum("role", &["a"]), true)]
#[case::same_rust_name(string_enum("user_role", &["a"]), string_enum("user-role", &["b"]), true)]
#[case::other_name(string_enum("role", &["a"]), string_enum("status", &["a"]), false)]
#[case::other_integers(integer_enum("role", &[("a", 1)]), integer_enum("role", &[("a", 2)]), true)]
#[case::same_integers(integer_enum("role", &[("a", 1)]), integer_enum("role", &[("a", 1)]), false)]
#[case::integer_and_string(integer_enum("role", &[("a", 1)]), string_enum("role", &["a"]), true)]
#[case::no_enum(string_enum("role", &["a"]), ColumnType::Simple(SimpleColumnType::Text), false)]
fn names_only_enums_that_clash(
    #[case] ours: ColumnType,
    #[case] theirs: ColumnType,
    #[case] named: bool,
) {
    let schema = [
        table("book_author", vec![ours]),
        table("member", vec![theirs]),
    ];
    let rendered = render_entity_with_schema(&schema[0], &schema);
    assert_eq!(
        rendered.contains("#[schema(name = \"BookAuthor"),
        named,
        "{rendered}"
    );
}

#[test]
fn an_enum_shared_by_two_columns_does_not_clash() {
    let role = || string_enum("role", &["a"]);
    let schema = [table("member", vec![role(), role()])];
    assert!(!render_entity_with_schema(&schema[0], &schema).contains("#[schema("));
}

/// `#[schema(..)]` is an attribute of the vespera derive; without it the enum
/// would not compile.
#[test]
fn does_not_name_enums_without_the_vespera_derive() {
    let mut config = SeaOrmConfig::default();
    config.extra_enum_derives = vec!["utoipa::ToSchema".into()];
    let role = || vec![string_enum("role", &["a"])];
    let schema = [table("member", role()), table("author", role())];
    let rendered = SeaOrmExporterWithConfig::new(&config, "")
        .render_entity_with_schema(&schema[0], &schema)
        .unwrap();
    assert!(!rendered.contains("#[schema("), "{rendered}");
}

/// Every composite key is omitted under the name its field took; a single
/// column key and the reverse side stay.
#[test]
fn omits_relations_over_composite_keys() {
    let place = TableDef {
        name: "place".into(),
        description: None,
        columns: vec![
            simple("tenant", SimpleColumnType::Integer),
            simple("id", SimpleColumnType::Integer),
        ],
        constraints: vec![pk(&["tenant", "id"])],
    };
    let route = TableDef {
        name: "route".into(),
        description: None,
        columns: ["id", "tenant", "start_id", "end_id", "member_id"]
            .map(|name| simple(name, SimpleColumnType::Integer))
            .to_vec(),
        constraints: vec![
            pk(&["id"]),
            fk(&["tenant", "start_id"], "place", &["tenant", "id"]),
            fk(&["tenant", "end_id"], "place", &["tenant", "id"]),
            fk(&["member_id"], "member", &["id"]),
        ],
    };
    let schema = [place, route, table("member", vec![])];
    let schema_type = |table: &TableDef| {
        render_entity_with_schema(table, &schema)
            .lines()
            .find(|line| line.starts_with("vespera::schema_type!"))
            .unwrap()
            .to_string()
    };
    assert_eq!(
        schema_type(&schema[1]),
        r#"vespera::schema_type!(Schema from Model, name = "RouteSchema", omit = ["place", "place_1"]);"#
    );
    assert_eq!(
        schema_type(&schema[0]),
        r#"vespera::schema_type!(Schema from Model, name = "PlaceSchema");"#
    );
}
