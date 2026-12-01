//! Web-only restore and permanent deletion. Ordinary Web and MCP deletes share the move operation.
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, FromRow, SqliteConnection};
use uuid::Uuid;

use crate::{
    App,
    api::{Error, Payload, Segment},
    library::{self, DeleteAction, DeletePreview, Target},
};

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/trash", get(list))
        .route("/trash/{kind}/{id}/restore", post(restore))
        .route("/trash/{kind}/{id}/purge-preview", get(purge_preview))
        .route("/trash/{kind}/{id}/purge", post(purge))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Collection,
    List,
    Entry,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::List => "list",
            Self::Entry => "entry",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Self::Collection => "collections",
            Self::List => "lists",
            Self::Entry => "entries",
        }
    }

    fn target(self, id: i64) -> Target {
        match self {
            Self::Collection => Target::Collection(id),
            Self::List => Target::List(id),
            Self::Entry => Target::Entry(id),
        }
    }
}

#[derive(FromRow, Serialize)]
struct Item {
    kind: String,
    id: i64,
    name: String,
    collection_name: Option<String>,
    trashed_at: i64,
    revision: String,
}

async fn list(State(app): State<App>) -> Result<Json<Vec<Item>>, Error> {
    Ok(Json(
        sqlx::query_as(
            "SELECT kind, id, name, collection_name, trashed_at, trash_id AS revision
        FROM trash_items ORDER BY trashed_at DESC, kind, id DESC",
        )
        .fetch_all(&app.store.db)
        .await?,
    ))
}

async fn find(conn: &mut SqliteConnection, kind: Kind, id: i64) -> Result<Option<Item>, Error> {
    Ok(sqlx::query_as(
        "SELECT kind, id, name, collection_name, trashed_at, trash_id AS revision
        FROM trash_items WHERE kind = ? AND id = ?",
    )
    .bind(kind.name())
    .bind(id)
    .fetch_optional(conn)
    .await?)
}

pub(crate) async fn move_to_trash(
    conn: &mut SqliteConnection,
    kind: Kind,
    id: i64,
) -> Result<(), Error> {
    let table = kind.table();
    // table is one of the static identifiers in Kind::table, never user input.
    let result = sqlx::query(AssertSqlSafe(format!(
        "UPDATE {table} SET trashed_at = CAST(unixepoch('subsec') * 1000 AS INTEGER),
        trash_id = ? WHERE id = ? AND id IN (SELECT id FROM active_{table})"
    )))
    .bind(Uuid::new_v4().to_string())
    .bind(id)
    .execute(conn)
    .await?;
    if result.rows_affected() != 1 {
        return Err(Error::missing(kind.name()));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    revision: String,
}

fn changed() -> Error {
    Error::new(
        StatusCode::CONFLICT,
        "trash item changed or is no longer available",
    )
}

async fn restore(
    State(app): State<App>,
    Segment((kind, id)): Segment<(Kind, i64)>,
    Payload(body): Payload<Restore>,
) -> Result<StatusCode, Error> {
    let mut tx = app.store.db.begin().await?;
    let result = sqlx::query(AssertSqlSafe(format!(
        "UPDATE {} SET trashed_at = NULL, trash_id = NULL WHERE id = ?
        AND id IN (SELECT id FROM trash_items WHERE kind = ? AND trash_id = ?)",
        kind.table()
    )))
    .bind(id)
    .bind(kind.name())
    .bind(body.revision)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(changed());
    }
    tx.commit().await?;
    app.github.wake();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct PurgePreview {
    preview: DeletePreview,
    confirmation: String,
}

async fn snapshot(
    conn: &mut SqliteConnection,
    item: Item,
    target: &Target,
) -> Result<DeletePreview, Error> {
    let object = serde_json::to_value(&item).map_err(Error::internal)?;
    // Item includes the unique ID of this move, not merely the row ID or timestamp.
    library::impact_snapshot(conn, target, object, None, DeleteAction::Permanent).await
}

async fn purge_preview(
    State(app): State<App>,
    Segment((kind, id)): Segment<(Kind, i64)>,
) -> Result<Json<PurgePreview>, Error> {
    let mut tx = app.store.db.begin().await?;
    let item = find(&mut tx, kind, id).await?.ok_or_else(changed)?;
    let preview = snapshot(&mut tx, item, &kind.target(id)).await?;
    tx.commit().await?;
    Ok(Json(PurgePreview {
        confirmation: preview.fingerprint.clone(),
        preview,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Purge {
    confirmation: String,
}

async fn purge(
    State(app): State<App>,
    Segment((kind, id)): Segment<(Kind, i64)>,
    Payload(body): Payload<Purge>,
) -> Result<StatusCode, Error> {
    let mut tx = app.store.db.begin().await?;
    let item = find(&mut tx, kind, id).await?.ok_or_else(changed)?;
    let target = kind.target(id);
    let preview = snapshot(&mut tx, item, &target).await?;
    if preview.fingerprint != body.confirmation {
        return Err(changed());
    }
    let keys = library::permanent_delete(&mut tx, &target).await?;
    tx.commit().await?;
    library::remove_files(&app.store, keys).await;
    Ok(StatusCode::NO_CONTENT)
}
