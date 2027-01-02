//! Values the database fills in have to be ones the application can read back.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "the SeaORM entity macros expand to async methods without an await"
)]

use sea_orm::entity::prelude::*;
use serde_json::{Value, json};
use vespertide_real_databases_tests::databases;

mod item {
    use sea_orm::entity::prelude::*;

    #[sea_orm::model]
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "item")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
    }

    impl ActiveModelBehavior for ActiveModel {}
}

mod part {
    use sea_orm::entity::prelude::*;

    #[sea_orm::model]
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "part")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: i32,
        pub code: Uuid,
        pub old_code: Uuid,
        pub label: String,
    }

    impl ActiveModelBehavior for ActiveModel {}
}

fn items() -> Value {
    json!([{
        "type": "create_table", "table": "item",
        "columns": [
            { "name": "id", "type": "uuid", "nullable": false, "default": "gen_random_uuid()" },
            { "name": "name", "type": "text", "nullable": false }
        ],
        "constraints": [{ "type": "primary_key", "columns": ["id"] }]
    }])
}

/// The application looks a row up by binding the id it read before.
#[tokio::test]
async fn a_generated_uuid_is_read_and_found_again() {
    for it in databases().await {
        it.migrate(&[items()]).await.unwrap();
        it.run(r#"INSERT INTO "item" ("name") VALUES ('a'), ('b')"#)
            .await
            .unwrap();

        let all = item::Entity::find().all(&it.db).await;
        let all = all.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));
        assert_eq!(all.len(), 2);
        assert_ne!(all[0].id, all[1].id);
        for row in all {
            let found = item::Entity::find_by_id(row.id).one(&it.db).await.unwrap();
            assert_eq!(found, Some(row), "{:?}", it.backend());
        }
        it.close().await;
    }
}

/// Rows that were there before get a value of their own, and a text column gets text.
#[tokio::test]
async fn old_rows_get_generated_uuids() {
    let init = json!([{
        "type": "create_table", "table": "part",
        "columns": [{ "name": "id", "type": "integer", "nullable": false }],
        "constraints": [{ "type": "primary_key", "columns": ["id"] }]
    }]);
    let text = json!({ "kind": "varchar", "length": 36 });
    let next = json!([
        {
            "type": "add_column", "table": "part", "fill_with": null,
            "column": { "name": "code", "type": "uuid", "nullable": false, "default": "gen_random_uuid()" }
        },
        {
            "type": "add_column", "table": "part", "fill_with": "gen_random_uuid()",
            "column": { "name": "old_code", "type": "uuid", "nullable": false }
        },
        {
            "type": "add_column", "table": "part", "fill_with": null,
            "column": { "name": "label", "type": text, "nullable": false, "default": "gen_random_uuid()" }
        }
    ]);
    for it in databases().await {
        it.migrate(std::slice::from_ref(&init)).await.unwrap();
        it.run(r#"INSERT INTO "part" ("id") VALUES (1), (2)"#)
            .await
            .unwrap();

        it.migrate(&[init.clone(), next.clone()]).await.unwrap();

        let all = part::Entity::find().all(&it.db).await;
        let all = all.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));
        assert_ne!(all[0].code, all[1].code, "{:?}", it.backend());
        assert_ne!(all[0].old_code, all[1].old_code, "{:?}", it.backend());
        assert!(
            Uuid::parse_str(&all[0].label).is_ok(),
            "{:?}: {}",
            it.backend(),
            all[0].label
        );
        it.close().await;
    }
}

#[tokio::test]
async fn a_backfill_is_written_for_each_database() {
    let init = json!([{
        "type": "create_table", "table": "visit",
        "columns": [
            { "name": "id", "type": "integer", "nullable": false },
            { "name": "seen_at", "type": "timestamptz", "nullable": true }
        ],
        "constraints": [{ "type": "primary_key", "columns": ["id"] }]
    }]);
    let next = json!([{
        "type": "modify_column_default", "table": "visit", "column": "seen_at",
        "new_default": "NOW()", "backfill": "NOW()"
    }]);
    for it in databases().await {
        it.migrate(std::slice::from_ref(&init)).await.unwrap();
        it.run(r#"INSERT INTO "visit" ("id") VALUES (1)"#)
            .await
            .unwrap();

        let done = it.migrate(&[init.clone(), next.clone()]).await;
        done.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));

        let left = it
            .rows(r#"SELECT 1 FROM "visit" WHERE "seen_at" IS NULL"#)
            .await;
        assert!(left.is_empty(), "{:?}", it.backend());
        it.close().await;
    }
}
