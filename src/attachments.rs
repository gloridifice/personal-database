use std::{
    collections::HashSet,
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use futures_util::StreamExt;
use image::{ImageFormat, ImageReader, Limits};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::{
    App,
    api::{Error, Parameters, Payload, Segment},
    library::{self, Target},
    store::{self, Attachment, Entry, Store},
};

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/entries/{id}/attachments", post(upload))
        .route(
            "/attachments/{id}",
            axum::routing::delete(delete_attachment),
        )
        .route("/attachments/{id}/download", get(download))
        .route("/attachments/{id}/preview", get(preview))
        .route("/entries/{id}/cover", put(set_cover))
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

async fn upload(
    State(app): State<App>,
    Segment(entry): Segment<i64>,
    Parameters(query): Parameters<UploadQuery>,
    body: Body,
) -> Result<(StatusCode, Json<Attachment>), Error> {
    let attachment = save_upload(&app.store, entry, query.name, body, None).await?;
    Ok((StatusCode::CREATED, Json(attachment)))
}

pub(crate) fn check_name(name: &str) -> Result<(), Error> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(Error::bad(
            "attachment name must not be empty or contain control characters",
        ));
    }
    Ok(())
}

pub(crate) async fn save_upload(
    store: &Store,
    entry: i64,
    name: String,
    body: Body,
    expected_size: Option<i64>,
) -> Result<Attachment, Error> {
    check_name(&name)?;
    {
        let mut conn = store.db.acquire().await?;
        store::require_entry(&mut conn, entry).await?;
    }

    let (file, staged) = tempfile::Builder::new()
        .prefix("upload-")
        .tempfile_in(&store.files)?
        .into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut chunks = body.into_data_stream();
    let mut size = 0i64;
    while let Some(chunk) = chunks.next().await {
        let Ok(chunk) = chunk else {
            // Finish any queued filesystem write before the temp path is dropped.
            let _ = file.flush().await;
            return Err(Error::bad("could not read attachment data"));
        };
        size = size
            .checked_add(chunk.len() as i64)
            .ok_or_else(|| Error::new(StatusCode::PAYLOAD_TOO_LARGE, "attachment is too large"))?;
        if expected_size.is_some_and(|expected| size > expected) {
            file.flush().await?;
            return Err(Error::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "received more bytes than declared",
            ));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    if expected_size.is_some_and(|expected| size != expected) {
        return Err(Error::bad("received fewer bytes than declared"));
    }
    file.sync_all().await?;
    drop(file);

    let (staged, media) = tokio::task::spawn_blocking({
        let name = name.clone();
        move || {
            let media = classify(&staged, &name)?;
            Ok::<_, std::io::Error>((staged, media))
        }
    })
    .await
    .map_err(Error::internal)??;
    let (kind, content_type) = media.map(|(a, b)| (Some(a), Some(b))).unwrap_or_default();
    let storage_key = format!("{}.blob", Uuid::new_v4());
    let path = store.files.join(&storage_key);
    let mut tx = store.db.begin().await?;
    store::require_entry(&mut tx, entry).await?;
    let attachment = sqlx::query_as::<_, Attachment>(
        "INSERT INTO attachments
        (entry_id, name, size, storage_key, preview_kind, media_type) VALUES (?, ?, ?, ?, ?, ?)
        RETURNING id, name, size, preview_kind",
    )
    .bind(entry)
    .bind(name)
    .bind(size)
    .bind(&storage_key)
    .bind(kind)
    .bind(content_type)
    .fetch_one(&mut *tx)
    .await?;
    // Put the durable bytes in place before exposing the row. Startup removes orphaned files
    // after a process interruption between the rename and the SQLite commit.
    staged.persist_noclobber(&path).map_err(Error::internal)?;
    #[cfg(unix)]
    if let Err(error) = File::open(&store.files).and_then(|dir| dir.sync_all()) {
        remove_file(path).await;
        return Err(error.into());
    }
    if let Err(error) = tx.commit().await {
        remove_file(path).await;
        return Err(error.into());
    }
    Ok(attachment)
}

#[derive(Deserialize)]
struct CoverInput {
    // A missing field is not the same as explicitly clearing the cover.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    attachment_id: Option<i64>,
}

async fn set_cover(
    State(app): State<App>,
    Segment(entry): Segment<i64>,
    Payload(body): Payload<CoverInput>,
) -> Result<Json<Entry>, Error> {
    Ok(Json(
        save_cover(&app.store, entry, body.attachment_id, None).await?,
    ))
}

pub(crate) async fn save_cover(
    store: &Store,
    entry: i64,
    attachment_id: Option<i64>,
    expected: Option<&str>,
) -> Result<Entry, Error> {
    let mut tx = store.db.begin().await?;
    if let Some(expected) = expected {
        let previous = store::entry(&mut tx, entry).await?;
        library::check_version(&library::entry_version(&previous)?, expected)?;
    } else {
        store::require_entry(&mut tx, entry).await?;
    }
    if let Some(id) = attachment_id {
        let (owner, kind) = sqlx::query_as::<_, (i64, Option<String>)>(
            "SELECT entry_id, preview_kind FROM attachments WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::missing("attachment"))?;
        if owner != entry || kind.as_deref() != Some("image") {
            return Err(Error::bad(
                "cover must be an image attachment of this entry",
            ));
        }
    }
    sqlx::query("UPDATE entries SET cover_attachment_id = ? WHERE id = ?")
        .bind(attachment_id)
        .bind(entry)
        .execute(&mut *tx)
        .await?;
    let entry = store::entry(&mut tx, entry).await?;
    tx.commit().await?;
    Ok(entry)
}

async fn delete_attachment(
    State(app): State<App>,
    Segment(id): Segment<i64>,
) -> Result<StatusCode, Error> {
    library::delete(&app.store, &Target::Attachment(id), None).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn remove_file(path: PathBuf) {
    if let Err(error) = tokio::fs::remove_file(&path).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!(
            "cannot remove {}: {error}; will retry on restart",
            path.display()
        );
    }
}

// Once a key has no row or pin, no future writer can reintroduce it: storage
// keys are unique and an export can only pin attachments from its own snapshot.
pub(crate) async fn remove_unreferenced(db: &sqlx::SqlitePool, dir: &Path, keys: Vec<String>) {
    if keys.is_empty() {
        return;
    }
    let candidates = serde_json::to_string(&keys).expect("serialize storage keys");
    let unreferenced = sqlx::query_scalar::<_, String>(
        "SELECT k.value FROM json_each(?) k
         WHERE NOT EXISTS (SELECT 1 FROM attachments WHERE storage_key = k.value)
         AND NOT EXISTS (SELECT 1 FROM share_pins WHERE storage_key = k.value)",
    )
    .bind(candidates)
    .fetch_all(db)
    .await;
    match unreferenced {
        Ok(keys) => {
            for key in keys {
                remove_file(dir.join(key)).await;
            }
        }
        Err(error) => eprintln!("file cleanup deferred until restart: {error}"),
    }
}

pub(crate) async fn clean_orphans(store: &Store) -> anyhow::Result<()> {
    let keys: HashSet<String> = sqlx::query_scalar(
        "SELECT storage_key FROM attachments UNION SELECT storage_key FROM share_pins",
    )
    .fetch_all(&store.db)
    .await?
    .into_iter()
    .collect();
    let mut files = tokio::fs::read_dir(&store.files).await?;
    while let Some(file) = files.next_entry().await? {
        let name = file.file_name();
        let Some(name) = name.to_str() else { continue };
        if (name.starts_with("upload-")
            || name
                .strip_suffix(".blob")
                .is_some_and(|id| Uuid::parse_str(id).is_ok()))
            && !keys.contains(name)
            && file.file_type().await?.is_file()
        {
            remove_file(file.path()).await;
        }
    }
    Ok(())
}

async fn download(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    request: Request,
) -> Result<Response, Error> {
    serve_attachment(&app.store, id, request, false).await
}

async fn preview(
    State(app): State<App>,
    Segment(id): Segment<i64>,
    request: Request,
) -> Result<Response, Error> {
    serve_attachment(&app.store, id, request, true).await
}

pub(crate) async fn serve_attachment(
    store: &Store,
    id: i64,
    request: Request,
    preview: bool,
) -> Result<Response, Error> {
    let mut conn = store.db.acquire().await?;
    let (key, name, media_type) = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT a.storage_key, a.name, a.media_type FROM attachments a
         JOIN active_entries e ON e.id = a.entry_id WHERE a.id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| Error::missing("attachment"))?;
    let (mode, mime) = if preview {
        (
            "inline",
            media_type.as_deref().ok_or_else(|| {
                Error::new(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "no preview for this attachment",
                )
            })?,
        )
    } else {
        ("attachment", "application/octet-stream")
    };
    let mime = mime.parse().map_err(Error::internal)?;
    let response = ServeFile::new_with_mime(store.files.join(key), &mime)
        .try_call(request)
        .await?;
    drop(conn);
    if response.status().is_client_error() || response.status().is_server_error() {
        let status = response.status();
        let mut error = Error::new(
            status,
            if status == StatusCode::NOT_FOUND {
                "attachment file not found"
            } else {
                "attachment could not be served"
            },
        )
        .into_response();
        if let Some(range) = response.headers().get(header::CONTENT_RANGE) {
            error
                .headers_mut()
                .insert(header::CONTENT_RANGE, range.clone());
        }
        return Ok(error);
    }
    let mut response = response.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_DISPOSITION, disposition(mode, &name)?);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
        ),
    );
    Ok(response)
}

fn disposition(mode: &str, name: &str) -> Result<HeaderValue, Error> {
    let fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic()
                && !matches!(
                    c,
                    '"' | '\\' | '/' | '%' | ':' | '<' | '>' | '|' | '?' | '*'
                )
                || c == ' '
            {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded = utf8_percent_encode(name, NON_ALPHANUMERIC);
    HeaderValue::from_str(&format!(
        "{mode}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .map_err(Error::internal)
}

type Media = (&'static str, &'static str);

pub(crate) fn classify(path: &Path, name: &str) -> std::io::Result<Option<Media>> {
    let ext = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut file = File::open(path)?;
    let mut head = Vec::new();
    (&mut file).take(64).read_to_end(&mut head)?;
    let image = match ext.as_str() {
        "jpg" | "jpeg" | "jfif" => Some((ImageFormat::Jpeg, "image/jpeg")),
        "png" | "apng" => Some((ImageFormat::Png, "image/png")),
        "gif" => Some((ImageFormat::Gif, "image/gif")),
        "webp" => Some((ImageFormat::WebP, "image/webp")),
        "bmp" => Some((ImageFormat::Bmp, "image/bmp")),
        _ => None,
    };
    if let Some((format, mime)) = image {
        if image::guess_format(&head).ok() != Some(format) {
            return Ok(None);
        }
        let mut reader = ImageReader::with_format(BufReader::new(File::open(path)?), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        return Ok(reader.decode().ok().map(|_| ("image", mime)));
    }
    let media = match ext.as_str() {
        "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "json" | "yaml" | "yml" | "toml"
        | "ini"
            if utf8_text(path)? =>
        {
            Some(("text", "text/plain; charset=utf-8"))
        }
        "pdf" if head.starts_with(b"%PDF-") => Some(("pdf", "application/pdf")),
        "mp3"
            if head.starts_with(b"ID3")
                || (head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0) =>
        {
            Some(("audio", "audio/mpeg"))
        }
        "wav" if riff(&head, b"WAVE") => Some(("audio", "audio/wav")),
        "ogg" | "oga" | "opus" if head.starts_with(b"OggS") => Some(("audio", "audio/ogg")),
        "flac" if head.starts_with(b"fLaC") => Some(("audio", "audio/flac")),
        "m4a" if head.get(4..8) == Some(b"ftyp") => Some(("audio", "audio/mp4")),
        "mp4" | "m4v" if head.get(4..8) == Some(b"ftyp") => Some(("video", "video/mp4")),
        "webm" if head.starts_with(b"\x1a\x45\xdf\xa3") => Some(("video", "video/webm")),
        "ogv" if head.starts_with(b"OggS") => Some(("video", "video/ogg")),
        _ => None,
    };
    Ok(media)
}

fn riff(head: &[u8], format: &[u8; 4]) -> bool {
    head.starts_with(b"RIFF") && head.get(8..12) == Some(format)
}

fn utf8_text(path: &Path) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let mut buffer = [0; 8192];
    let mut carry = 0;
    loop {
        let n = file.read(&mut buffer[carry..])?;
        if n == 0 {
            return Ok(carry == 0);
        }
        let end = n + carry;
        if buffer[..end]
            .iter()
            .any(|&b| b.is_ascii_control() && !matches!(b, b'\r' | b'\n' | b'\t' | 0x0c))
        {
            return Ok(false);
        }
        carry = match std::str::from_utf8(&buffer[..end]) {
            Ok(_) => 0,
            Err(error) if error.error_len().is_none() => {
                buffer.copy_within(error.valid_up_to()..end, 0);
                end - error.valid_up_to()
            }
            Err(_) => return Ok(false),
        };
    }
}
