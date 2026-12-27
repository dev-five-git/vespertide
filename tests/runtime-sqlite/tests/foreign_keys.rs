//! Rebuilding a `SQLite` table must not touch the rows that reference it (#214).

use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, Statement,
};
use vespertide::{
    MigrationError,
    runtime::{EmbeddedMigration, run_embedded_migrations},
};

const INIT: &str = "CREATE TABLE \"parent\" (id INTEGER PRIMARY KEY);\0\
    CREATE TABLE \"child\" (id INTEGER PRIMARY KEY, parent_id INTEGER NOT NULL \
    REFERENCES \"parent\" (id) ON DELETE CASCADE);\0";
const REBUILD: &str = "CREATE TABLE \"parent_temp\" (id INTEGER PRIMARY KEY, kind TEXT NOT NULL DEFAULT 'a');\0\
    INSERT INTO \"parent_temp\" (id) SELECT id FROM \"parent\";\0\
    DROP TABLE \"parent\";\0\
    ALTER TABLE \"parent_temp\" RENAME TO \"parent\";\0";

async fn number(db: &DatabaseConnection, sql: &str) -> i32 {
    let stmt = Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned());
    let row = db.query_one_raw(stmt).await.unwrap().expect("a row");
    row.try_get_by_index(0).unwrap()
}

async fn execute(db: &DatabaseConnection, sql: &str) {
    let stmt = Statement::from_string(DatabaseBackend::Sqlite, sql.to_owned());
    db.execute_raw(stmt).await.unwrap();
}

async fn migrate(db: &DatabaseConnection, second: &'static str) -> Result<(), MigrationError> {
    let migrations = [
        EmbeddedMigration::new(1, "init", "init", "", "", INIT),
        EmbeddedMigration::new(2, "next", "next", "", "", second),
    ];
    run_embedded_migrations(db, "versions", false, &migrations).await
}

/// Two parents, the first with two children, at version 1.
async fn seed(db: &DatabaseConnection) {
    let init = [EmbeddedMigration::new(1, "init", "init", "", "", INIT)];
    run_embedded_migrations(db, "versions", false, &init)
        .await
        .unwrap();
    execute(db, "INSERT INTO parent VALUES (1), (2)").await;
    execute(db, "INSERT INTO child VALUES (1, 1), (2, 1)").await;
}

async fn seeded() -> DatabaseConnection {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    seed(&db).await;
    assert_eq!(number(&db, "PRAGMA foreign_keys").await, 1);
    db
}

#[tokio::test]
async fn a_rebuild_keeps_the_children() {
    let db = seeded().await;

    migrate(&db, REBUILD).await.unwrap();

    assert_eq!(number(&db, "SELECT COUNT(*) FROM parent WHERE kind = 'a'").await, 2);
    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 2);
    assert_eq!(number(&db, "SELECT MAX(version) FROM versions").await, 2);
    assert_eq!(number(&db, "PRAGMA foreign_keys").await, 1);
}

/// The pragma belongs to a connection, so it must run on the one that migrates.
#[tokio::test]
async fn a_rebuild_keeps_the_children_with_a_pool() {
    let path = std::env::temp_dir().join(format!("vespertide-fk-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut options = ConnectOptions::new(format!("sqlite://{}?mode=rwc", path.display()));
    options.min_connections(4).max_connections(4);
    let db = Database::connect(options).await.unwrap();
    seed(&db).await;

    migrate(&db, REBUILD).await.unwrap();

    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 2);
    for _ in 0..8 {
        assert_eq!(number(&db, "PRAGMA foreign_keys").await, 1);
    }
    db.close().await.unwrap();
    std::fs::remove_file(&path).unwrap();
}

#[tokio::test]
async fn a_failed_rebuild_changes_nothing_and_restores_enforcement() {
    let db = seeded().await;
    let broken: &str = Box::leak(format!("{REBUILD}THIS IS NOT SQL;\0").into_boxed_str());

    let err = migrate(&db, broken).await.unwrap_err();

    assert!(err.to_string().contains("THIS IS NOT SQL"), "{err}");
    let sql = "SELECT COUNT(*) FROM pragma_table_info('parent') WHERE name = 'kind'";
    assert_eq!(number(&db, sql).await, 0);
    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 2);
    assert_eq!(number(&db, "SELECT MAX(version) FROM versions").await, 1);
    assert_eq!(number(&db, "PRAGMA foreign_keys").await, 1);
}

#[tokio::test]
async fn a_rebuild_that_leaves_dangling_rows_is_refused() {
    let db = seeded().await;
    let sql = format!("{REBUILD}DELETE FROM \"parent\" WHERE id = 1;\0");

    let err = migrate(&db, Box::leak(sql.into_boxed_str())).await.unwrap_err();

    assert!(err.to_string().contains("2 dangling"), "{err}");
    assert_eq!(number(&db, "SELECT COUNT(*) FROM parent").await, 2);
    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 2);
    assert_eq!(number(&db, "PRAGMA foreign_keys").await, 1);
}

/// `SQLite` does not check the rows it already has when a key is added, and by
/// default the migration does not change them either (#229).
#[tokio::test]
async fn adding_a_key_that_rows_violate_is_refused() {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    let init = "CREATE TABLE \"parent\" (id INTEGER PRIMARY KEY);\0\
        CREATE TABLE \"child\" (id INTEGER PRIMARY KEY, parent_id INTEGER);\0";
    let add_key = "CREATE TABLE \"child_temp\" (id INTEGER PRIMARY KEY, parent_id INTEGER, \
        FOREIGN KEY (parent_id) REFERENCES \"parent\" (id));\0\
        INSERT INTO \"child_temp\" SELECT * FROM \"child\";\0\
        DROP TABLE \"child\";\0\
        ALTER TABLE \"child_temp\" RENAME TO \"child\";\0";
    let first = EmbeddedMigration::new(1, "init", "init", "", "", init);
    let second = EmbeddedMigration::new(2, "next", "next", "", "", add_key);
    run_embedded_migrations(&db, "versions", false, &[first])
        .await
        .unwrap();
    execute(&db, "INSERT INTO child VALUES (1, NULL), (2, 9)").await;
    let first = EmbeddedMigration::new(1, "init", "init", "", "", init);
    let both = [first, second];

    let err = run_embedded_migrations(&db, "versions", false, &both)
        .await
        .unwrap_err();

    assert!(err.to_string().contains("1 dangling"), "{err}");
    assert_eq!(number(&db, "SELECT parent_id FROM child WHERE id = 2").await, 9);
    assert_eq!(number(&db, "SELECT MAX(version) FROM versions").await, 1);

    execute(&db, "UPDATE child SET parent_id = NULL WHERE id = 2").await;
    run_embedded_migrations(&db, "versions", false, &both)
        .await
        .unwrap();
    assert_eq!(number(&db, "SELECT MAX(version) FROM versions").await, 2);
}

/// Rows that dangled before the migration are not its fault.
#[tokio::test]
async fn rows_that_already_dangled_do_not_block_a_rebuild() {
    let db = seeded().await;
    execute(&db, "PRAGMA foreign_keys = OFF").await;
    execute(&db, "INSERT INTO child VALUES (3, 99)").await;
    execute(&db, "PRAGMA foreign_keys = ON").await;

    migrate(&db, REBUILD).await.unwrap();

    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 3);
}

#[tokio::test]
async fn without_a_rebuild_deletes_still_cascade() {
    let db = seeded().await;

    migrate(&db, "DELETE FROM \"parent\" WHERE id = 1;\0")
        .await
        .unwrap();

    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 0);
}

#[tokio::test]
async fn enforcement_that_was_off_stays_off() {
    let db = seeded().await;
    execute(&db, "PRAGMA foreign_keys = OFF").await;

    migrate(&db, REBUILD).await.unwrap();

    assert_eq!(number(&db, "SELECT COUNT(*) FROM child").await, 2);
    assert_eq!(number(&db, "PRAGMA foreign_keys").await, 0);
}
