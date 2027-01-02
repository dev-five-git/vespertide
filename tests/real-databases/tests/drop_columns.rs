//! Dropping a column takes the constraints on it along, on every database.

use serde_json::{Value, json};
use vespertide_real_databases_tests::databases;

fn init() -> Value {
    json!([
        {
            "type": "create_table", "table": "owner",
            "columns": [{ "name": "id", "type": "integer", "nullable": false }],
            "constraints": [{ "type": "primary_key", "columns": ["id"] }]
        },
        {
            "type": "create_table", "table": "folder",
            "columns": [
                { "name": "id", "type": "integer", "nullable": false },
                { "name": "name", "type": "text", "nullable": false },
                { "name": "owner_id", "type": "integer", "nullable": false },
                { "name": "depth", "type": "integer", "nullable": false, "default": 1 }
            ],
            "constraints": [
                { "type": "primary_key", "columns": ["id"] },
                {
                    "type": "foreign_key", "columns": ["owner_id"], "ref_table": "owner",
                    "ref_columns": ["id"], "on_delete": "cascade"
                },
                { "type": "index", "columns": ["owner_id"] },
                { "type": "unique", "columns": ["name", "owner_id"] },
                { "type": "check", "name": "depth_is_positive", "expr": "depth > 0 AND depth <> owner_id" }
            ]
        }
    ])
}

#[tokio::test]
async fn a_column_goes_with_its_constraints() {
    let drop =
        |column: &str| json!([{ "type": "delete_column", "table": "folder", "column": column }]);
    for it in databases().await {
        it.migrate(&[init()]).await.unwrap();
        it.run(r#"INSERT INTO "owner" VALUES (11), (12)"#)
            .await
            .unwrap();
        it.run(
            r#"INSERT INTO "folder" ("id", "name", "owner_id") VALUES (1, 'a', 11), (2, 'a', 12)"#,
        )
        .await
        .unwrap();

        // Both rows are called 'a', so a unique left on `name` alone would refuse this.
        let done = it.migrate(&[init(), drop("owner_id")]).await;
        done.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));

        it.run(r#"INSERT INTO "folder" ("id", "name") VALUES (3, 'a')"#)
            .await
            .unwrap();
        it.run(r#"DELETE FROM "owner""#).await.unwrap();
        assert_eq!(
            it.texts(r#"SELECT "name" FROM "folder""#).await,
            ["a", "a", "a"]
        );
        it.close().await;
    }
}
