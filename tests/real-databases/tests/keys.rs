//! `text` columns in keys behave the same on every database.

use sea_orm::DatabaseBackend;
use serde_json::{Value, json};
use vespertide_real_databases_tests::databases;

fn text(name: &str) -> Value {
    json!({ "name": name, "type": "text", "nullable": false })
}

fn tables() -> Value {
    json!([
        {
            "type": "create_table", "table": "account",
            "columns": [text("email"), text("name")],
            "constraints": [
                { "type": "primary_key", "columns": ["email"] },
                { "type": "index", "columns": ["name", "email"] }
            ]
        },
        {
            "type": "create_table", "table": "token",
            "columns": [
                { "name": "id", "type": "uuid", "nullable": false, "default": "gen_random_uuid()" },
                { "name": "owner", "type": "uuid", "nullable": true },
                text("hash"),
                text("email")
            ],
            "constraints": [
                { "type": "primary_key", "columns": ["id"] },
                { "type": "unique", "columns": ["owner", "hash"] },
                { "type": "unique", "columns": ["hash"] },
                {
                    "type": "foreign_key", "columns": ["email"], "ref_table": "account",
                    "ref_columns": ["email"], "on_delete": "cascade"
                }
            ]
        }
    ])
}

#[tokio::test]
async fn text_keys_tell_letters_and_spaces_apart() {
    for it in databases().await {
        let done = it.migrate(&[tables()]).await;
        done.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));

        it.run(r#"INSERT INTO "account" ("email", "name") VALUES ('a', 'x'), ('A', 'x'), ('a ', 'x'), ('가', 'x')"#)
            .await
            .unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));
        let again = r#"INSERT INTO "account" ("email", "name") VALUES ('a', 'y')"#;
        assert!(it.run(again).await.is_err(), "{:?}", it.backend());

        it.run(r#"INSERT INTO "token" ("hash", "email") VALUES ('h', 'a'), ('H', 'A')"#)
            .await
            .unwrap();
        for bad in ["('h', 'A')", "('other', 'b')"] {
            let sql = format!(r#"INSERT INTO "token" ("hash", "email") VALUES {bad}"#);
            assert!(
                it.run(&sql).await.is_err(),
                "{:?} accepted {bad}",
                it.backend()
            );
        }
        it.close().await;
    }
}

/// `MySQL` needs a length, and refuses what does not fit instead of cutting it.
#[tokio::test]
async fn a_long_key_is_never_cut() {
    for it in databases().await {
        it.migrate(&[tables()]).await.unwrap();
        let insert = |length: usize| {
            let email = "a".repeat(length);
            format!(r#"INSERT INTO "account" ("email", "name") VALUES ('{email}', 'x')"#)
        };
        it.run(&insert(384)).await.unwrap();
        let fits = it.run(&insert(385)).await.is_ok();
        assert_eq!(fits, it.backend() != DatabaseBackend::MySql);
        let longest = it.texts(r#"SELECT "email" FROM "account""#).await;
        assert!(
            longest
                .iter()
                .all(|email| [384, 385].contains(&email.len()))
        );
        it.close().await;
    }
}

#[tokio::test]
async fn a_key_is_added_to_text_that_is_there() {
    let init = json!([{
        "type": "create_table", "table": "project",
        "columns": [
            { "name": "id", "type": "integer", "nullable": false },
            { "name": "code", "type": "text", "nullable": true, "default": "'none'" }
        ],
        "constraints": [{ "type": "primary_key", "columns": ["id"] }]
    }]);
    let next = json!([
        { "type": "add_constraint", "table": "project", "constraint": { "type": "unique", "columns": ["code"] } },
        { "type": "modify_column_nullable", "table": "project", "column": "code", "nullable": false, "fill_with": "'empty'" },
        {
            "type": "replace_constraint", "table": "project",
            "from": { "type": "unique", "columns": ["code"] },
            "to": { "type": "unique", "columns": ["code", "id"] }
        },
        {
            "type": "replace_constraint", "table": "project",
            "from": { "type": "unique", "columns": ["code", "id"] },
            "to": { "type": "unique", "columns": ["code"] }
        },
        { "type": "remove_constraint", "table": "project", "constraint": { "type": "unique", "columns": ["code"] } }
    ]);
    for it in databases().await {
        it.migrate(std::slice::from_ref(&init)).await.unwrap();
        it.run(r#"INSERT INTO "project" ("id", "code") VALUES (1, 'A'), (2, 'a'), (3, NULL)"#)
            .await
            .unwrap();

        let done = it.migrate(&[init.clone(), next.clone()]).await;
        done.unwrap_or_else(|e| panic!("{:?}: {e}", it.backend()));

        it.run(r#"INSERT INTO "project" ("id") VALUES (4)"#)
            .await
            .unwrap();
        let codes = it
            .texts(r#"SELECT "code" FROM "project" ORDER BY "id""#)
            .await;
        assert_eq!(codes, ["A", "a", "empty", "none"], "{:?}", it.backend());

        // Out of the key, the column takes any length again.
        let long = "a".repeat(5000);
        let sql = format!(r#"INSERT INTO "project" ("id", "code") VALUES (5, '{long}')"#);
        it.run(&sql).await.unwrap();
        it.close().await;
    }
}
