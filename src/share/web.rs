use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde::Deserialize;
use tower_http::services::ServeFile;

use super::{Kind, Owner, Status, Task, Upload};
use crate::{
    App,
    api::{Error, Payload, Segment},
};

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/share/tasks", get(list))
        .route("/share/tasks/{id}", get(get_task))
        .route("/share/exports", post(export))
        .route("/share/exports/{id}/download", get(download))
        .route("/share/imports", post(import))
        .route("/share/imports/{id}/upload", put(chunk))
        .route("/share/imports/{id}/confirm", post(confirm))
}

async fn list(State(app): State<App>) -> Result<impl IntoResponse, Error> {
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(app.share.jobs.list().await?),
    ))
}

async fn get_task(
    State(app): State<App>,
    Segment(id): Segment<String>,
) -> Result<impl IntoResponse, Error> {
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(app.share.jobs.get(&id, Owner::Web).await?),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportRequest {}

async fn export(
    State(app): State<App>,
    Payload(_): Payload<ExportRequest>,
) -> Result<(StatusCode, Json<Task>), Error> {
    Ok((
        StatusCode::ACCEPTED,
        Json(app.share.jobs.start_export().await?),
    ))
}

async fn import(
    State(app): State<App>,
    Payload(upload): Payload<Upload>,
) -> Result<(StatusCode, Json<Task>), Error> {
    Ok((
        StatusCode::CREATED,
        Json(app.share.jobs.start_import(Owner::Web, upload).await?),
    ))
}

pub(crate) fn content_range(headers: &HeaderMap) -> Result<&str, Error> {
    let mut values = headers.get_all(header::CONTENT_RANGE).iter();
    let value = values
        .next()
        .and_then(|v| v.to_str().ok())
        .filter(|_| values.next().is_none());
    value.ok_or_else(|| Error::bad("one Content-Range header is required"))
}

async fn chunk(
    State(app): State<App>,
    Segment(id): Segment<String>,
    request: Request,
) -> Result<Json<Task>, Error> {
    let (parts, body) = request.into_parts();
    Ok(Json(
        app.share
            .jobs
            .put_chunk(&id, Owner::Web, content_range(&parts.headers)?, body)
            .await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    preview_id: String,
}

async fn confirm(
    State(app): State<App>,
    Segment(id): Segment<String>,
    Payload(approval): Payload<Approval>,
) -> Result<(StatusCode, Json<Task>), Error> {
    Ok((
        StatusCode::ACCEPTED,
        Json(
            app.share
                .jobs
                .confirm(&id, Owner::Web, &approval.preview_id)
                .await?,
        ),
    ))
}

async fn download(
    State(app): State<App>,
    Segment(id): Segment<String>,
    mut request: Request,
) -> Result<Response, Error> {
    let jobs = &app.share.jobs;
    let job = jobs.lookup(&id, Owner::Web).await?;
    if job.kind != Kind::Export {
        return Err(Error::missing("share export"));
    }
    job.in_status(Status::Completed)?;
    let file = jobs.dir(&job.id).join("output.zip");
    let etag = HeaderValue::from_str(&format!("\"{}\"", job.id)).map_err(Error::internal)?;
    if let Some(if_range) = request.headers().get(header::IF_RANGE) {
        let same_date = tokio::fs::metadata(&file)
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .is_some_and(|t| if_range.as_bytes() == httpdate::fmt_http_date(t).as_bytes());
        if if_range != etag && !same_date {
            request.headers_mut().remove(header::RANGE);
        }
    }
    let mut response =
        ServeFile::new_with_mime(file, &"application/zip".parse().expect("ZIP MIME type"))
            .try_call(request)
            .await?
            .into_response();
    if response.status() == StatusCode::NOT_FOUND {
        return Err(Error::missing("export ZIP"));
    }
    let headers = response.headers_mut();
    headers.insert(header::ETAG, etag);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", job.name))
            .map_err(Error::internal)?,
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    Ok(response)
}
