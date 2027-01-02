//! Every typed action has to work on a table that already holds rows.

use serde_json::{Value, json};
use vespertide_real_databases_tests::databases;

fn init() -> Value {
    json!([
        {
            "type": "create_table", "table": "team",
            "columns": [
                { "name": "id", "type": "integer", "nullable": false },
                { "name": "name", "type": { "kind": "varchar", "length": 50 }, "nullable": false },
                { "name": "made_at", "type": "timestamptz", "nullable": false, "default": "NOW()" },
                { "name": "tags", "type": "json", "nullable": false, "default": "'[]'::json" }
            ],
            "constraints": [
                { "type": "primary_key", "columns": ["id"] },
                { "type": "unique", "columns": ["name"] }
            ]
        },
        {
            "type": "create_table", "table": "user",
            "columns": [
                { "name": "id", "type": "integer", "nullable": false },
                { "name": "team_id", "type": "integer", "nullable": false },
                { "name": "nick", "type": "text", "nullable": true },
                { "name": "age", "type": "integer", "nullable": false, "default": 0 },
                {
                    "name": "role", "nullable": false, "default": "'member'",
                    "type": { "kind": "enum", "name": "role", "values": ["owner", "pm", "member"] }
                }
            ],
            "constraints": [
                { "type": "primary_key", "columns": ["id"] },
                {
                    "type": "foreign_key", "columns": ["team_id"], "ref_table": "team",
                    "ref_columns": ["id"], "on_delete": "cascade"
                },
                { "type": "index", "columns": ["team_id"] },
                { "type": "check", "name": "check_age", "expr": "age >= 0" }
            ]
        }
    ])
}

#[tokio::test]
async fn every_action_keeps_the_rows() {
    let next = json!([
        {
            "type": "add_column", "table": "user", "fill_with": "'none'",
            "column": { "name": "email", "type": { "kind": "varchar", "length": 99 }, "nullable": false }
        },
        {
            "type": "add_column", "table": "user", "fill_with": null,
            "column": { "name": "seen_at", "type": "timestamptz", "nullable": false, "default": "NOW()" }
        },
        { "type": "rename_column", "table": "user", "from": "nick", "to": "nickname" },
        { "type": "modify_column_nullable", "table": "user", "column": "nickname", "nullable": false, "fill_with": "'-'" },
        { "type": "modify_column_default", "table": "user", "column": "age", "new_default": "1" },
        { "type": "modify_column_type", "table": "user", "column": "age", "new_type": "big_int" },
        {
            "type": "modify_column_type", "table": "user", "column": "role", "fill_with": { "pm": "member" },
            "new_type": { "kind": "enum", "name": "role", "values": ["owner", "member"] }
        },
        { "type": "modify_column_comment", "table": "user", "column": "age", "new_comment": "years" },
        { "type": "add_constraint", "table": "user", "constraint": { "type": "index", "columns": ["age"] } },
        { "type": "remove_constraint", "table": "user", "constraint": { "type": "check", "name": "check_age", "expr": "age >= 0" } },
        { "type": "rename_table", "from": "user", "to": "member" }
    ]);
    for it in databases().await {
        it.migrate(&[init()]).await.unwrap();
        it.run(r#"INSERT INTO "team" ("id", "name") VALUES (1, 'a')"#)
            .await
            .unwrap();
        it.run(r#"INSERT INTO "user" ("id", "team_id", "nick", "role") VALUES (1, 1, 'kim', 'pm'), (2, 1, NULL, 'owner')"#)
            .await
            .unwrap();

        it.migrate(&[init(), next.clone()]).await.unwrap();

        it.run(r#"INSERT INTO "member" ("id", "team_id", "nickname", "email") VALUES (3, 1, 'lee', 'lee@x.kr')"#)
            .await
            .unwrap();
        let sql = r#"SELECT CONCAT("nickname", ' ', "email", ' ', "role", ' ', "age") FROM "member" ORDER BY "id""#;
        let expected = [
            "kim none member 0",
            "- none owner 0",
            "lee lee@x.kr member 1",
        ];
        assert_eq!(it.texts(sql).await, expected, "{:?}", it.backend());
        it.run(r#"DELETE FROM "team""#).await.unwrap();
        assert!(
            it.rows(r#"SELECT 1 FROM "member""#).await.is_empty(),
            "{:?}",
            it.backend()
        );
        it.close().await;
    }
}

#[tokio::test]
async fn constraints_refuse_bad_rows() {
    for it in databases().await {
        it.migrate(&[init()]).await.unwrap();
        it.run(r#"INSERT INTO "team" ("id", "name") VALUES (1, 'a')"#)
            .await
            .unwrap();
        for bad in [
            r#"INSERT INTO "team" ("id", "name") VALUES (2, 'a')"#,
            r#"INSERT INTO "user" ("id", "team_id") VALUES (1, 9)"#,
            r#"INSERT INTO "user" ("id", "team_id", "age") VALUES (1, 1, -1)"#,
            r#"INSERT INTO "user" ("id", "team_id", "role") VALUES (1, 1, 'guest')"#,
        ] {
            assert!(
                it.run(bad).await.is_err(),
                "{:?} accepted {bad}",
                it.backend()
            );
        }
        it.close().await;
    }
}

/// Starting the application again must not apply anything twice.
#[tokio::test]
async fn applied_migrations_do_not_run_again() {
    for it in databases().await {
        for _ in 0..2 {
            it.migrate(&[init()]).await.unwrap();
        }
        assert_eq!(
            it.rows(r#"SELECT 1 FROM "vespertide_version""#).await.len(),
            1
        );
        it.close().await;
    }
}
