//! The clean-up that runs ahead of `ADD CONSTRAINT` deletes production rows, so
//! these tests look at the rows that are left rather than at the SQL text. By
//! default there is no clean-up: the rows stay and the database refuses.

use rstest::rstest;
use rusqlite::Connection;
use vespertide_core::{
    CheckViolationStrategy, ColumnDef, ColumnType, ConstraintKind, ForeignKeyOrphanStrategy,
    KeepPolicy, MigrationAction, PrimaryKeyAdditionStrategy, SimpleColumnType, TableConstraint,
    TableDef, UniqueConstraintStrategy,
};
use vespertide_query::{DatabaseBackend, build_action_queries};

const ORPHANS: [ForeignKeyOrphanStrategy; 2] = [
    ForeignKeyOrphanStrategy::NullifyOrphans,
    ForeignKeyOrphanStrategy::DeleteOrphans,
];

fn table(name: &str, columns: &[&str]) -> TableDef {
    let integer = |name: &str, nullable| {
        ColumnDef::new(
            name,
            ColumnType::Simple(SimpleColumnType::Integer),
            nullable,
        )
    };
    TableDef {
        name: name.into(),
        description: None,
        columns: std::iter::once(integer("id", false))
            .chain(columns.iter().map(|column| integer(column, true)))
            .collect(),
        constraints: vec![TableConstraint::PrimaryKey {
            auto_increment: false,
            columns: vec!["id".into()],
            strategy: PrimaryKeyAdditionStrategy::default(),
        }],
    }
}

fn foreign_key(
    columns: &[&str],
    to: &str,
    ref_columns: &[&str],
    orphan_strategy: ForeignKeyOrphanStrategy,
) -> TableConstraint {
    TableConstraint::ForeignKey {
        name: None,
        columns: columns.iter().map(|c| (*c).into()).collect(),
        ref_table: to.into(),
        ref_columns: ref_columns.iter().map(|c| (*c).into()).collect(),
        on_delete: None,
        on_update: None,
        orphan_strategy,
    }
}

/// Add `constraint` and return `target`'s rows. See [`add_to`].
fn left_after(
    schema: &[TableDef],
    rows: &str,
    target: &str,
    constraint: TableConstraint,
) -> String {
    let (refused, left) = add_to(schema, rows, target, constraint);
    assert_eq!(refused, None);
    left
}

/// Create `schema`, insert `rows` and add `constraint` to `target` the way the
/// migration runtime does. Returns why it was refused, if it was, and `target`'s
/// rows as `1:a,b` separated by spaces.
fn add_to(
    schema: &[TableDef],
    rows: &str,
    target: &str,
    constraint: TableConstraint,
) -> (Option<String>, String) {
    let db = Connection::open_in_memory().unwrap();
    // As the migration runtime does while it rebuilds tables.
    db.pragma_update(None, "foreign_keys", false).unwrap();
    let run = |action: &MigrationAction, schema: &[TableDef]| {
        let queries = build_action_queries(DatabaseBackend::Sqlite, action, schema).unwrap();
        queries.iter().try_for_each(|query| {
            let sql = query.build(DatabaseBackend::Sqlite);
            db.execute_batch(&sql).map_err(|e| format!("{e}: {sql}"))
        })
    };
    for table in schema {
        let create = MigrationAction::CreateTable {
            table: table.name.clone(),
            columns: table.columns.clone(),
            constraints: table.constraints.clone(),
        };
        run(&create, &[]).unwrap();
    }
    db.execute_batch(rows).unwrap();

    let add = MigrationAction::AddConstraint {
        table: target.into(),
        constraint,
    };
    db.execute_batch("BEGIN").unwrap();
    let added = run(&add, schema).and_then(|()| {
        let mut dangling = db.prepare("PRAGMA foreign_key_check").unwrap();
        if dangling.exists([]).unwrap() {
            return Err("dangling reference left".into());
        }
        Ok(())
    });
    let end = if added.is_ok() { "COMMIT" } else { "ROLLBACK" };
    db.execute_batch(end).unwrap();

    let found = schema.iter().find(|table| table.name == target).unwrap();
    let columns: Vec<String> = found.columns[1..]
        .iter()
        .map(|column| format!("COALESCE({}, 'NULL')", column.name))
        .collect();
    let sql = format!(
        "SELECT COALESCE(GROUP_CONCAT(line, ' '), '') FROM \
         (SELECT id || ':' || {} AS line FROM \"{target}\" ORDER BY id)",
        columns.join(" || ',' || ")
    );
    let left = db.query_row(&sql, [], |row| row.get(0)).unwrap();
    (added.err(), left)
}

/// The data belongs to whoever runs the migration: unless the file says
/// otherwise nothing is deleted or changed, and the constraint is refused.
#[rstest]
#[case::unique(
    TableConstraint::Unique {
        name: None,
        columns: vec!["parent_id".into()],
        strategy: UniqueConstraintStrategy::default(),
    },
    "UNIQUE constraint failed"
)]
#[case::primary_key(
    TableConstraint::PrimaryKey {
        auto_increment: false,
        columns: vec!["parent_id".into()],
        strategy: PrimaryKeyAdditionStrategy::default(),
    },
    "UNIQUE constraint failed"
)]
#[case::foreign_key(
    foreign_key(&["parent_id"], "parent", &["id"], ForeignKeyOrphanStrategy::default()),
    "dangling"
)]
#[case::check(
    TableConstraint::Check {
        name: "small".into(),
        expr: "parent_id < 9".into(),
        strategy: CheckViolationStrategy::default(),
    },
    "CHECK constraint failed"
)]
fn by_default_bad_rows_stay_and_the_constraint_is_refused(
    #[case] constraint: TableConstraint,
    #[case] reason: &str,
) {
    let mut child = table("child", &["parent_id"]);
    if constraint.kind() == ConstraintKind::PrimaryKey {
        child.constraints.clear();
    }
    let schema = [table("parent", &[]), child];
    let rows = "INSERT INTO parent VALUES (1); INSERT INTO child VALUES (1, 1), (2, 1), (3, 9)";

    let (refused, left) = add_to(&schema, rows, "child", constraint.clone());

    let refused = refused.expect("must be refused");
    assert!(refused.contains(reason), "{refused}");
    assert_eq!(left, "1:1 2:1 3:9");
    let add = MigrationAction::AddConstraint {
        table: "child".into(),
        constraint,
    };
    for backend in [DatabaseBackend::Postgres, DatabaseBackend::MySql] {
        for query in build_action_queries(backend, &add, &schema).unwrap() {
            let sql = query.build(backend);
            assert!(
                !sql.starts_with("DELETE") && !sql.starts_with("UPDATE"),
                "{sql}"
            );
        }
    }
}

#[rstest]
#[case::keep_first(KeepPolicy::First, "1:NULL 2:NULL 3:7 5:8")]
#[case::keep_last(KeepPolicy::Last, "1:NULL 2:NULL 4:7 5:8")]
fn unique_removes_duplicates_but_never_nulls(#[case] keep: KeepPolicy, #[case] left: &str) {
    let unique = TableConstraint::Unique {
        name: None,
        columns: vec!["phone".into()],
        strategy: UniqueConstraintStrategy::DeleteDuplicates { keep },
    };
    let rows = "INSERT INTO account VALUES (1, NULL), (2, NULL), (3, 7), (4, 7), (5, 8)";

    let schema = [table("account", &["phone"])];

    assert_eq!(left_after(&schema, rows, "account", unique), left);
}

/// NULL passes a CHECK, so only the rows that really break it are touched.
#[rstest]
#[case::nullify(
    CheckViolationStrategy::NullifyViolatingColumn { column: "qty".into() },
    "1:NULL 2:NULL 3:7"
)]
#[case::delete(CheckViolationStrategy::DeleteViolatingRows, "2:NULL 3:7")]
fn check_only_touches_the_rows_that_break_it(
    #[case] strategy: CheckViolationStrategy,
    #[case] left: &str,
) {
    let check = TableConstraint::Check {
        name: "positive".into(),
        expr: "qty > 0".into(),
        strategy,
    };
    let rows = "INSERT INTO item VALUES (1, -5), (2, NULL), (3, 7)";

    let schema = [table("item", &["qty"])];

    assert_eq!(left_after(&schema, rows, "item", check), left);
}

/// One NULL is enough to make a composite key distinct.
#[test]
fn composite_unique_ignores_rows_with_any_null() {
    let unique = TableConstraint::Unique {
        name: None,
        columns: vec!["a".into(), "b".into()],
        strategy: UniqueConstraintStrategy::DeleteDuplicates {
            keep: KeepPolicy::First,
        },
    };
    let rows = "INSERT INTO t VALUES (1, 1, 1), (2, 1, 1), (3, 1, NULL), (4, 1, NULL)";

    let left = left_after(&[table("t", &["a", "b"])], rows, "t", unique);

    assert_eq!(left, "1:1,1 3:1,NULL 4:1,NULL");
}

/// A row without a reference is not an orphan, whatever the strategy.
#[rstest]
fn rows_without_a_reference_are_kept(#[values(0, 1)] strategy: usize) {
    let strategy = ORPHANS[strategy];
    let schema = [table("parent", &[]), table("child", &["parent_id"])];
    let rows = "INSERT INTO parent VALUES (1); INSERT INTO child VALUES (1, 1), (2, NULL), (3, 9)";

    let fk = foreign_key(&["parent_id"], "parent", &["id"], strategy);
    let left = left_after(&schema, rows, "child", fk);

    let expected = match strategy {
        ForeignKeyOrphanStrategy::NullifyOrphans => "1:1 2:NULL 3:NULL",
        _ => "1:1 2:NULL",
    };
    assert_eq!(left, expected);
}

/// Without an alias both sides of the join named the inner table, so every row
/// looked orphaned.
#[rstest]
fn a_self_reference_only_loses_real_orphans(#[values(0, 1)] strategy: usize) {
    let strategy = ORPHANS[strategy];
    let rows = "INSERT INTO comment VALUES (1, NULL), (2, 1), (3, 2), (4, 9)";

    let fk = foreign_key(&["parent_id"], "comment", &["id"], strategy);
    let left = left_after(&[table("comment", &["parent_id"])], rows, "comment", fk);

    let expected = match strategy {
        ForeignKeyOrphanStrategy::NullifyOrphans => "1:NULL 2:1 3:2 4:NULL",
        _ => "1:NULL 2:1 3:2",
    };
    assert_eq!(left, expected);
}

/// `MATCH SIMPLE`: a composite reference with one NULL is not checked, so its
/// other column must survive.
#[test]
fn a_partly_null_composite_reference_is_left_alone() {
    let mut parent = table("parent", &["a", "b"]);
    parent.constraints.push(TableConstraint::Unique {
        name: None,
        columns: vec!["a".into(), "b".into()],
        strategy: UniqueConstraintStrategy::default(),
    });
    let schema = [parent, table("child", &["x", "y"])];
    let rows = "INSERT INTO parent VALUES (1, 1, 1); \
                INSERT INTO child VALUES (1, 1, 1), (2, 5, NULL), (3, 5, 5)";

    let fk = foreign_key(
        &["x", "y"],
        "parent",
        &["a", "b"],
        ForeignKeyOrphanStrategy::NullifyOrphans,
    );

    assert_eq!(
        left_after(&schema, rows, "child", fk),
        "1:1,1 2:5,NULL 3:NULL,NULL"
    );
}

/// `MySQL` refuses to modify a table it is reading from (error 1093) unless the
/// read goes through a derived table it cannot merge.
#[test]
fn mysql_reads_the_target_through_a_derived_table() {
    let schema = [table("comment", &["parent_id"])];
    let build = |constraint| {
        let add = MigrationAction::AddConstraint {
            table: "comment".into(),
            constraint,
        };
        build_action_queries(DatabaseBackend::MySql, &add, &schema).unwrap()[0]
            .build(DatabaseBackend::MySql)
    };

    let fk = foreign_key(&["parent_id"], "comment", &["id"], ORPHANS[1]);
    assert!(build(fk).contains("FROM (SELECT DISTINCT `id` FROM `comment`) AS"));
    let unique = TableConstraint::Unique {
        name: None,
        columns: vec!["parent_id".into()],
        strategy: UniqueConstraintStrategy::DeleteDuplicates {
            keep: KeepPolicy::First,
        },
    };
    assert!(build(unique).contains("IN (SELECT `id` FROM (SELECT `id`, ROW_NUMBER()"));
}
