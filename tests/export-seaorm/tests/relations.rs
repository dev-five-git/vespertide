//! Relations that compile but follow the wrong foreign key (#232).

use export_seaorm::models::place;
use sea_orm::{
    ConnectionTrait, Database, DatabaseConnection, EntityTrait, JoinType, QueryOrder, QuerySelect,
    RelationTrait,
};

/// Route 1 goes from place 10 to place 20, and so does the only road.
async fn database() -> DatabaseConnection {
    let db = Database::connect("sqlite::memory:").await.unwrap();
    db.execute_unprepared(
        "CREATE TABLE place (tenant INTEGER, id INTEGER, role TEXT, PRIMARY KEY (tenant, id));
         CREATE TABLE route (id INTEGER PRIMARY KEY, tenant INTEGER, start_id INTEGER, end_id INTEGER, role TEXT);
         CREATE TABLE road (tenant INTEGER, from_id INTEGER, to_id INTEGER, PRIMARY KEY (tenant, from_id, to_id));
         INSERT INTO place VALUES (1, 10, 'a'), (1, 20, 'a');
         INSERT INTO route VALUES (1, 1, 10, 20, 'a');
         INSERT INTO road VALUES (1, 10, 20);",
    )
    .await
    .unwrap();
    db
}

async fn places_joined_by(db: &DatabaseConnection, relation: place::Relation) -> Vec<i32> {
    place::Entity::find()
        .join(JoinType::InnerJoin, relation.def())
        .all(db)
        .await
        .unwrap()
        .iter()
        .map(|place| place.id)
        .collect()
}

#[tokio::test]
async fn each_reverse_relation_follows_its_own_foreign_key() {
    let db = database().await;
    assert_eq!(places_joined_by(&db, place::Relation::Route).await, [10]);
    assert_eq!(
        places_joined_by(&db, place::Relation::RouteTenant).await,
        [20]
    );
}

#[tokio::test]
async fn a_self_junction_links_both_ways() {
    let db = database().await;
    let places = place::Entity::find()
        .order_by_asc(place::Column::Id)
        .all(&db)
        .await
        .unwrap();
    let mut found = Vec::new();
    for place in &places {
        let to = place
            .find_to_ids_via_road_from_from_id()
            .all(&db)
            .await
            .unwrap();
        let from = place
            .find_from_ids_via_road_from_to_id()
            .all(&db)
            .await
            .unwrap();
        let ids = |places: Vec<place::Model>| places.iter().map(|p| p.id).collect::<Vec<_>>();
        found.push((place.id, ids(to), ids(from)));
    }
    assert_eq!(found, [(10, vec![20], vec![]), (20, vec![], vec![10])]);
}
