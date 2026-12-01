use axum::{
    Json, Router,
    extract::{FromRequest, FromRequestParts, Path, Query, Request, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

use crate::{
    App,
    library::{self, NamedKind, Target},
    store::{
        self, Author, AuthorUpdate, CollectionNav, Entry, EntryInput, NameInput, Named, NewEntry,
        Tag, TagInput, WriteTarget,
    },
};

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/navigation", get(navigation))
        .route("/collections", post(create_collection))
        .route(
            "/collections/{id}",
            put(update_collection).delete(delete_collection),
        )
        .route("/collections/{id}/lists", post(create_list))
        .route("/lists/{id}", put(update_list).delete(delete_list))
        .route("/collections/{id}/tags", get(tags).post(create_tag))
        .route("/tags/{id}", put(update_tag).delete(delete_tag))
        .route("/authors", get(authors).post(create_author))
        .route("/authors/{id}", put(update_author).delete(delete_author))
        .route("/collections/{id}/entries", get(entries).post(create_entry))
        .route(
            "/entries/{id}",
            get(entry).put(update_entry).delete(delete_entry),
        )
}

pub(crate) async fn not_found() -> Error {
    Error::missing("resource")
}
pub(crate) async fn method_not_allowed() -> Error {
    Error::new(StatusCode::METHOD_NOT_ALLOWED, "method not allowed")
}

#[derive(Debug)]
pub(crate) struct Error {
    pub(crate) status: StatusCode,
    pub(crate) message: String,
}

impl Error {
    pub(crate) fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub(crate) fn missing(resource: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, format!("{resource} not found"))
    }

    pub(crate) fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub(crate) fn internal(error: impl std::fmt::Display) -> Self {
        eprintln!("request failed: {error}");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::internal(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::internal(error)
    }
}

pub(crate) struct Segment<T>(pub(crate) T);
pub(crate) struct Parameters<T>(pub(crate) T);
pub(crate) struct Payload<T>(pub(crate) T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Segment<T> {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Error> {
        Path::from_request_parts(parts, state)
            .await
            .map(|Path(value)| Self(value))
            .map_err(|e| Error::new(e.status(), e.body_text()))
    }
}

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Parameters<T> {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Error> {
        Query::from_request_parts(parts, state)
            .await
            .map(|Query(value)| Self(value))
            .map_err(|e| Error::new(e.status(), e.body_text()))
    }
}

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequest<S> for Payload<T> {
    type Rejection = Error;
    async fn from_request(request: Request, state: &S) -> Result<Self, Error> {
        Json::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|e| Error::new(e.status(), e.body_text()))
    }
}

async fn navigation(State(app): State<App>) -> Result<Json<Navigation>, Error> {
    Ok(Json(Navigation {
        collections: store::navigation(&app.store.db).await?,
    }))
}

#[derive(serde::Serialize)]
struct Navigation {
    collections: Vec<CollectionNav>,
}

type Created<T> = (StatusCode, Json<T>);
fn created<T>(resource: T) -> Created<T> {
    (StatusCode::CREATED, Json(resource))
}

async fn create_collection(
    State(app): State<App>,
    Payload(body): Payload<NameInput>,
) -> Result<Created<Named>, Error> {
    Ok(created(
        library::create_named(&app.store, None, &body.name).await?,
    ))
}

async fn update_collection(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<NameInput>,
) -> Result<Json<Named>, Error> {
    Ok(Json(
        library::rename(&app.store, NamedKind::Collection, id, &body.name, None).await?,
    ))
}

async fn delete_collection(
    State(app): State<App>,
    Segment(id): Segment<i64>,
) -> Result<StatusCode, Error> {
    delete(&app, Target::Collection(id)).await
}

async fn create_list(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<NameInput>,
) -> Result<Created<Named>, Error> {
    Ok(created(
        library::create_named(&app.store, Some(id), &body.name).await?,
    ))
}

async fn update_list(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<NameInput>,
) -> Result<Json<Named>, Error> {
    Ok(Json(
        library::rename(&app.store, NamedKind::List, id, &body.name, None).await?,
    ))
}

async fn delete_list(
    State(app): State<App>,
    Segment(id): Segment<i64>,
) -> Result<StatusCode, Error> {
    delete(&app, Target::List(id)).await
}

async fn tags(State(app): State<App>, Segment(id): Segment<i64>) -> Result<Json<Vec<Tag>>, Error> {
    let mut conn = app.store.db.acquire().await?;
    Ok(Json(store::tags(&mut conn, id).await?))
}

async fn create_tag(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<TagInput>,
) -> Result<Created<Tag>, Error> {
    Ok(created(
        library::save_tag(&app.store, WriteTarget::NewIn(id), body, None).await?,
    ))
}

async fn update_tag(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<TagInput>,
) -> Result<Json<Tag>, Error> {
    Ok(Json(
        library::save_tag(&app.store, WriteTarget::Existing(id), body, None).await?,
    ))
}

async fn delete_tag(
    State(app): State<App>,
    Segment(id): Segment<i64>,
) -> Result<StatusCode, Error> {
    delete(&app, Target::Tag(id)).await
}

async fn authors(State(app): State<App>) -> Result<Json<Vec<Author>>, Error> {
    Ok(Json(library::authors(&app.store).await?))
}

async fn create_author(
    State(app): State<App>,
    Payload(body): Payload<Author>,
) -> Result<Created<Author>, Error> {
    Ok(created(library::create_author(&app.store, body).await?))
}

async fn update_author(
    State(app): State<App>,
    Segment(id): Segment<String>,
    Payload(body): Payload<AuthorUpdate>,
) -> Result<Json<Author>, Error> {
    Ok(Json(
        library::update_author(&app.store, &id, body, None).await?,
    ))
}

async fn delete_author(
    State(app): State<App>,
    Segment(id): Segment<String>,
) -> Result<StatusCode, Error> {
    delete(&app, Target::Author(id)).await
}

#[derive(Deserialize)]
struct EntryQuery {
    #[serde(default)]
    q: String,
    list_id: Option<i64>,
}

async fn entries(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Parameters(query): Parameters<EntryQuery>,
) -> Result<Json<Vec<Entry>>, Error> {
    let mut conn = app.store.db.acquire().await?;
    Ok(Json(
        store::entries(&mut conn, id, query.list_id, &query.q, 0, -1).await?,
    ))
}

async fn entry(State(app): State<App>, Segment(id): Segment<i64>) -> Result<Json<Entry>, Error> {
    let mut conn = app.store.db.acquire().await?;
    Ok(Json(store::entry(&mut conn, id).await?))
}

async fn create_entry(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<NewEntry>,
) -> Result<Created<Entry>, Error> {
    Ok(created(
        library::save_entry(&app, WriteTarget::NewIn(id), body.into()).await?,
    ))
}

async fn update_entry(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    Payload(body): Payload<EntryInput>,
) -> Result<Json<Entry>, Error> {
    Ok(Json(
        library::save_entry(&app, WriteTarget::Existing(id), body).await?,
    ))
}

async fn delete_entry(
    State(app): State<App>,
    Segment(id): Segment<i64>,
) -> Result<StatusCode, Error> {
    delete(&app, Target::Entry(id)).await
}

async fn delete(app: &App, target: Target) -> Result<StatusCode, Error> {
    library::delete(&app.store, &target, None).await?;
    Ok(StatusCode::NO_CONTENT)
}
