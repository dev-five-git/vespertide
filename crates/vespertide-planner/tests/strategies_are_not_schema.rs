//! A strategy says what to do with the rows that are there while a constraint
//! is added. The database keeps no trace of it, so it must not count as a
//! difference between the models and the migrations.

use rstest::rstest;
use vespertide_core::{
    CheckViolationStrategy, ColumnDef, ColumnType, ForeignKeyOrphanStrategy, KeepPolicy,
    MigrationAction, MigrationPlan, PrimaryKeyAdditionStrategy, SimpleColumnType, TableConstraint,
    TableDef, UniqueConstraintStrategy,
};
use vespertide_planner::{plan_next_migration, schema_from_plans};

const LAST: KeepPolicy = KeepPolicy::Last;

fn unique(strategy: UniqueConstraintStrategy) -> TableConstraint {
    TableConstraint::Unique {
        name: None,
        columns: vec!["phone".into()],
        strategy,
    }
}

fn primary_key(strategy: PrimaryKeyAdditionStrategy) -> TableConstraint {
    TableConstraint::PrimaryKey {
        auto_increment: false,
        columns: vec!["id".into()],
        strategy,
    }
}

fn foreign_key(orphan_strategy: ForeignKeyOrphanStrategy) -> TableConstraint {
    TableConstraint::ForeignKey {
        name: None,
        columns: vec!["phone".into()],
        ref_table: "account".into(),
        ref_columns: vec!["id".into()],
        on_delete: None,
        on_update: None,
        orphan_strategy,
    }
}

fn check(strategy: CheckViolationStrategy) -> TableConstraint {
    TableConstraint::Check {
        name: "phone_positive".into(),
        expr: "phone > 0".into(),
        strategy,
    }
}

fn columns() -> Vec<ColumnDef> {
    let integer = |name: &str, nullable| {
        ColumnDef::new(
            name,
            ColumnType::Simple(SimpleColumnType::Integer),
            nullable,
        )
    };
    vec![integer("id", false), integer("phone", true)]
}

fn plan(version: u32, action: MigrationAction) -> MigrationPlan {
    MigrationPlan {
        id: String::new(),
        comment: None,
        created_at: None,
        version,
        actions: vec![action],
    }
}

/// Migrations that create the table and then add `constraint`.
fn added(constraint: TableConstraint) -> Vec<MigrationPlan> {
    let create = MigrationAction::CreateTable {
        table: "account".into(),
        columns: columns(),
        constraints: vec![],
    };
    let add = MigrationAction::AddConstraint {
        table: "account".into(),
        constraint,
    };
    vec![plan(1, create), plan(2, add)]
}

fn model(constraints: Vec<TableConstraint>) -> TableDef {
    TableDef {
        name: "account".into(),
        description: None,
        columns: columns(),
        constraints,
    }
}

#[rstest]
#[case::unique(
    unique(UniqueConstraintStrategy::DeleteDuplicates { keep: LAST }),
    unique(UniqueConstraintStrategy::default())
)]
#[case::primary_key(
    primary_key(PrimaryKeyAdditionStrategy::DeleteDuplicates { keep: LAST }),
    primary_key(PrimaryKeyAdditionStrategy::default())
)]
#[case::foreign_key(
    foreign_key(ForeignKeyOrphanStrategy::DeleteOrphans),
    foreign_key(ForeignKeyOrphanStrategy::default())
)]
#[case::check(
    check(CheckViolationStrategy::NullifyViolatingColumn { column: "phone".into() }),
    check(CheckViolationStrategy::default())
)]
fn a_chosen_strategy_is_not_a_change(
    #[case] migrated: TableConstraint,
    #[case] in_model: TableConstraint,
) {
    let next = plan_next_migration(&[model(vec![in_model])], &added(migrated)).unwrap();

    assert_eq!(next.actions, vec![]);
}

/// Files written before the strategy was chosen, or by hand, may leave it out
/// when they refer to a constraint that was added with one.
#[test]
fn later_migrations_find_the_constraint_without_its_strategy() {
    let delete = unique(UniqueConstraintStrategy::DeleteDuplicates { keep: LAST });
    let plain = unique(UniqueConstraintStrategy::default());
    let named = TableConstraint::Unique {
        name: Some("one_phone".into()),
        columns: vec!["phone".into()],
        strategy: UniqueConstraintStrategy::default(),
    };
    let mut plans = added(delete);
    plans.push(plan(
        3,
        MigrationAction::AddConstraint {
            table: "account".into(),
            constraint: plain.clone(),
        },
    ));
    assert_eq!(schema_from_plans(&plans).unwrap()[0].constraints.len(), 1);

    let mut replaced = plans.clone();
    replaced.push(plan(
        4,
        MigrationAction::ReplaceConstraint {
            table: "account".into(),
            from: plain.clone(),
            to: named.clone(),
        },
    ));
    let schema = schema_from_plans(&replaced).unwrap();
    assert_eq!(schema[0].constraints, vec![named]);

    plans.push(plan(
        4,
        MigrationAction::RemoveConstraint {
            table: "account".into(),
            constraint: plain,
        },
    ));
    assert_eq!(schema_from_plans(&plans).unwrap()[0].constraints, vec![]);
}
