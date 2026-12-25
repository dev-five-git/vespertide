use super::*;
use rstest::rstest;

#[test]
fn test_reverse_relations_has_many() {
    use vespertide_core::{ColumnType, SimpleColumnType};

    // user table
    let user = TableDef {
        name: "user".into(),
        description: None,
        columns: vec![ColumnDef {
            name: "id".into(),
            r#type: ColumnType::Simple(SimpleColumnType::Uuid),
            nullable: false,
            default: None,
            comment: None,
            primary_key: None,
            unique: None,
            index: None,
            foreign_key: None,
        }],
        constraints: vec![TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into()],
            strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
        }],
    };

    // post table with FK to user (not PK, so has_many)
    let post = TableDef {
        name: "post".into(),
        description: None,
        columns: vec![
            ColumnDef {
                name: "id".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Uuid),
                nullable: false,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
            ColumnDef {
                name: "user_id".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Uuid),
                nullable: false,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
        ],
        constraints: vec![
            TableConstraint::PrimaryKey {
                auto_increment: false,
                columns: vec!["id".into()],
                strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
            },
            TableConstraint::ForeignKey {
                name: None,
                columns: vec!["user_id".into()],
                ref_table: "user".into(),
                ref_columns: vec!["id".into()],
                on_delete: None,
                on_update: None,
                orphan_strategy: vespertide_core::ForeignKeyOrphanStrategy::default(),
            },
        ],
    };

    let schema = vec![user.clone(), post];

    // Render user with schema context - should have has_many to posts
    let rendered = render_entity_with_schema(&user, &schema);

    assert!(rendered.contains("#[sea_orm(has_many)]"));
    assert!(rendered.contains("HasMany<super::post::Entity>"));
    assert!(rendered.contains("pub posts:")); // pluralized field name
    // has_many should NOT have from/to attributes
    assert!(!rendered.contains("has_many, from"));
}

#[test]
fn test_reverse_relations_has_one() {
    use vespertide_core::{ColumnType, SimpleColumnType};

    // user table
    let user = TableDef {
        name: "user".into(),
        description: None,
        columns: vec![ColumnDef {
            name: "id".into(),
            r#type: ColumnType::Simple(SimpleColumnType::Uuid),
            nullable: false,
            default: None,
            comment: None,
            primary_key: None,
            unique: None,
            index: None,
            foreign_key: None,
        }],
        constraints: vec![TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into()],
            strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
        }],
    };

    // profile table with FK to user that is also the PK (one-to-one)
    let profile = TableDef {
        name: "profile".into(),
        description: None,
        columns: vec![
            ColumnDef {
                name: "user_id".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Uuid),
                nullable: false,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
            ColumnDef {
                name: "bio".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Text),
                nullable: true,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
        ],
        constraints: vec![
            TableConstraint::PrimaryKey {
                auto_increment: false,
                columns: vec!["user_id".into()],
                strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
            },
            TableConstraint::ForeignKey {
                name: None,
                columns: vec!["user_id".into()],
                ref_table: "user".into(),
                ref_columns: vec!["id".into()],
                on_delete: None,
                on_update: None,
                orphan_strategy: vespertide_core::ForeignKeyOrphanStrategy::default(),
            },
        ],
    };

    let schema = vec![user.clone(), profile];

    // Render user with schema context - should have has_one to profile
    let rendered = render_entity_with_schema(&user, &schema);

    assert!(rendered.contains("#[sea_orm(has_one)]"));
    assert!(rendered.contains("HasOne<super::profile::Entity>"));
    assert!(rendered.contains("pub profile:")); // singular field name
    // has_one should NOT have from/to attributes
    assert!(!rendered.contains("has_one, from"));
}

#[test]
fn test_reverse_relations_unique_fk() {
    use vespertide_core::{ColumnType, SimpleColumnType};

    // user table
    let user = TableDef {
        name: "user".into(),
        description: None,
        columns: vec![ColumnDef {
            name: "id".into(),
            r#type: ColumnType::Simple(SimpleColumnType::Uuid),
            nullable: false,
            default: None,
            comment: None,
            primary_key: None,
            unique: None,
            index: None,
            foreign_key: None,
        }],
        constraints: vec![TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into()],
            strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
        }],
    };

    // settings table with unique FK to user (one-to-one via UNIQUE constraint)
    let settings = TableDef {
        name: "settings".into(),
        description: None,
        columns: vec![
            ColumnDef {
                name: "id".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Uuid),
                nullable: false,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
            ColumnDef {
                name: "user_id".into(),
                r#type: ColumnType::Simple(SimpleColumnType::Uuid),
                nullable: false,
                default: None,
                comment: None,
                primary_key: None,
                unique: None,
                index: None,
                foreign_key: None,
            },
        ],
        constraints: vec![
            TableConstraint::PrimaryKey {
                auto_increment: false,
                columns: vec!["id".into()],
                strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
            },
            TableConstraint::ForeignKey {
                name: None,
                columns: vec!["user_id".into()],
                ref_table: "user".into(),
                ref_columns: vec!["id".into()],
                on_delete: None,
                on_update: None,
                orphan_strategy: vespertide_core::ForeignKeyOrphanStrategy::default(),
            },
            TableConstraint::Unique {
                name: None,
                columns: vec!["user_id".into()],
                strategy: vespertide_core::UniqueConstraintStrategy::DeleteDuplicates {
                    keep: vespertide_core::KeepPolicy::First,
                },
            },
        ],
    };

    let schema = vec![user.clone(), settings];

    // Render user with schema context - should have has_one (because of UNIQUE)
    let rendered = render_entity_with_schema(&user, &schema);

    assert!(rendered.contains("#[sea_orm(has_one)]"));
    assert!(rendered.contains("HasOne<super::settings::Entity>"));
    assert!(rendered.contains("pub settings:")); // singular field name
    // has_one should NOT have from/to attributes
    assert!(!rendered.contains("has_one, from"));
}

/// `table(columns)` with an `id` primary key. Each column is
/// `(name, referenced table, unique)`.
fn table_with_fks(name: &str, columns: &[(&str, &str, bool)]) -> TableDef {
    use vespertide_core::{ColumnType, SimpleColumnType};

    let column = |name: &str| ColumnDef {
        name: name.into(),
        r#type: ColumnType::Simple(SimpleColumnType::Integer),
        nullable: false,
        default: None,
        comment: None,
        primary_key: None,
        unique: None,
        index: None,
        foreign_key: None,
    };
    let mut constraints = vec![TableConstraint::PrimaryKey {
        auto_increment: false,
        columns: vec!["id".into()],
        strategy: vespertide_core::PrimaryKeyAdditionStrategy::default(),
    }];
    for (name, ref_table, unique) in columns {
        constraints.push(TableConstraint::ForeignKey {
            name: None,
            columns: vec![(*name).into()],
            ref_table: (*ref_table).into(),
            ref_columns: vec!["id".into()],
            on_delete: None,
            on_update: None,
            orphan_strategy: vespertide_core::ForeignKeyOrphanStrategy::default(),
        });
        if *unique {
            constraints.push(TableConstraint::Unique {
                name: None,
                columns: vec![(*name).into()],
                strategy: vespertide_core::UniqueConstraintStrategy::DeleteDuplicates {
                    keep: vespertide_core::KeepPolicy::First,
                },
            });
        }
    }
    TableDef {
        name: name.into(),
        description: None,
        columns: std::iter::once("id")
            .chain(columns.iter().map(|(name, ..)| *name))
            .map(column)
            .collect(),
        constraints,
    }
}

/// SeaORM ignores `via_rel` on `has_one`, so the pair never compiles (#220).
#[rstest]
#[case::two_fks_to_the_same_table(
    &[],
    &[("owner_id", "account", true), ("editor_id", "account", false)],
    "pub owner_profiles: HasMany<super::profile::Entity>"
)]
#[case::tables_that_reference_each_other(
    &[("main_profile_id", "profile", false)],
    &[("account_id", "account", true)],
    "pub profiles: HasMany<super::profile::Entity>"
)]
fn ambiguous_one_to_one_falls_back_to_has_many(
    #[case] account_fks: &[(&str, &str, bool)],
    #[case] profile_fks: &[(&str, &str, bool)],
    #[case] expected: &str,
) {
    let account = table_with_fks("account", account_fks);
    let schema = vec![account.clone(), table_with_fks("profile", profile_fks)];

    let rendered = render_entity_with_schema(&account, &schema);

    assert!(!rendered.contains("has_one"), "{rendered}");
    assert!(rendered.contains(expected), "{rendered}");
}
