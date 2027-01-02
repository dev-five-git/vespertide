//! Runs migrations on `PostgreSQL`, `MySQL` and `SQLite` the way an application does:
//! the SQL comes from the same calls as `vespertide_migration!` and the runtime applies it.

use std::sync::atomic::{AtomicU32, Ordering};

use sea_orm::{
    ConnectionTrait, Database, DatabaseBackend, DatabaseConnection, DbErr, QueryResult, Statement,
};
use serde_json::{Value, json};
use vespertide::{
    MigrationError,
    runtime::{EmbeddedMigration, run_embedded_migrations},
};
use vespertide_core::{MigrationPlan, TableDef};
use vespertide_planner::apply_action;
use vespertide_query::{BuiltQuery, build_plan_queries};

/// A database made for one test.
pub struct TestDb {
    pub db: DatabaseConnection,
    /// The server connection and the name to drop. `SQLite` lives in memory.
    made: Option<(DatabaseConnection, String)>,
}

/// An empty database on every backend. An unreachable server fails the test:
/// skipping it would look like a pass.
pub async fn databases() -> [TestDb; 3] {
    let postgres = server("TEST_POSTGRES_URL", "postgres://postgres@127.0.0.1:55432");
    let mysql = server("TEST_MYSQL_URL", "mysql://root@127.0.0.1:53306");
    let sqlite = Database::connect("sqlite::memory:").await.unwrap();
    [
        create(&postgres, "postgres").await,
        create(&mysql, "mysql").await,
        TestDb {
            db: sqlite,
            made: None,
        },
    ]
}

fn server(variable: &str, default: &str) -> String {
    std::env::var(variable).unwrap_or_else(|_| default.to_owned())
}

async fn create(server: &str, admin: &str) -> TestDb {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("vespertide_{}_{next}", std::process::id());
    let admin = Database::connect(format!("{server}/{admin}"))
        .await
        .unwrap_or_else(|e| {
            panic!("{server}: {e}\ndocker compose -f tests/real-databases/compose.yml up -d --wait")
        });
    admin
        .execute_unprepared(&format!("CREATE DATABASE {name}"))
        .await
        .unwrap();
    let db = Database::connect(format!("{server}/{name}")).await.unwrap();
    TestDb {
        db,
        made: Some((admin, name)),
    }
}

impl TestDb {
    pub fn backend(&self) -> DatabaseBackend {
        self.db.get_database_backend()
    }

    /// Applies `plans`, each a list of actions as written in a migration file.
    /// Like an application, call it again with more plans to apply the new ones.
    pub async fn migrate(&self, plans: &[Value]) -> Result<(), MigrationError> {
        run_embedded_migrations(&self.db, "vespertide_version", false, &embed(plans)).await
    }

    pub async fn run(&self, sql: &str) -> Result<(), DbErr> {
        self.db.execute_unprepared(&self.quoted(sql)).await?;
        Ok(())
    }

    pub async fn rows(&self, sql: &str) -> Vec<QueryResult> {
        let statement = Statement::from_string(self.backend(), self.quoted(sql));
        self.db.query_all_raw(statement).await.unwrap()
    }

    /// The first column of every row.
    pub async fn texts(&self, sql: &str) -> Vec<String> {
        let rows = self.rows(sql).await;
        rows.iter()
            .map(|row| row.try_get_by_index(0).unwrap())
            .collect()
    }

    /// Tests write names in double quotes, which `MySQL` reads as text.
    fn quoted(&self, sql: &str) -> String {
        if self.backend() == DatabaseBackend::MySql {
            sql.replace('"', "`")
        } else {
            sql.to_owned()
        }
    }

    pub async fn close(self) {
        self.db.close().await.unwrap();
        if let Some((admin, name)) = self.made {
            admin
                .execute_unprepared(&format!("DROP DATABASE {name}"))
                .await
                .unwrap();
            admin.close().await.unwrap();
        }
    }
}

fn embed(plans: &[Value]) -> Vec<EmbeddedMigration> {
    let mut schema: Vec<TableDef> = Vec::new();
    let mut embedded = Vec::new();
    for (version, actions) in (1..).zip(plans) {
        let plan = json!({ "version": version, "comment": null, "actions": actions });
        let plan: MigrationPlan = serde_json::from_value(plan).unwrap();
        let queries = build_plan_queries(&plan, &schema).unwrap();
        for action in &plan.actions {
            apply_action(&mut schema, action).unwrap();
        }
        let postgres = blob(
            queries.iter().flat_map(|q| &q.postgres),
            DatabaseBackend::Postgres,
        );
        let mysql = blob(
            queries.iter().flat_map(|q| &q.mysql),
            DatabaseBackend::MySql,
        );
        let sqlite = blob(
            queries.iter().flat_map(|q| &q.sqlite),
            DatabaseBackend::Sqlite,
        );
        embedded.push(EmbeddedMigration::new(
            version, "", "", postgres, mysql, sqlite,
        ));
    }
    embedded
}

fn blob<'a>(
    queries: impl Iterator<Item = &'a BuiltQuery>,
    backend: DatabaseBackend,
) -> &'static str {
    let backend = match backend {
        DatabaseBackend::MySql => vespertide_query::DatabaseBackend::MySql,
        DatabaseBackend::Sqlite => vespertide_query::DatabaseBackend::Sqlite,
        _ => vespertide_query::DatabaseBackend::Postgres,
    };
    let sql: String = queries.map(|q| q.build(backend) + "\0").collect();
    Box::leak(sql.into_boxed_str())
}
