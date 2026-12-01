use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::{OriginalUri, State},
    http::{Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::Notify,
    task::JoinHandle,
    time::{sleep, timeout},
};
use tower::ServiceExt;
use url::Url;

use crate::{App, github};

struct Fixture {
    root: tempfile::TempDir,
    client: github::Client,
}

impl Fixture {
    fn new(client: github::Client) -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            client,
        }
    }

    fn local() -> Self {
        Self::new(github::Client::public().unwrap())
    }

    fn data(&self) -> PathBuf {
        self.root.path().join("data")
    }

    async fn app(&self) -> App {
        App::open(self.data(), self.client.clone()).await.unwrap()
    }

    async fn router(&self) -> Router {
        self.app().await.router(self.root.path().join("dist"))
    }
}

async fn request(app: &Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}

async fn api(app: &Router, method: &str, route: &str, body: Option<Value>, expected: u16) -> Value {
    let mut req = Request::builder().method(method).uri(route);
    let body = if let Some(body) = body {
        req = req.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    let response = request(app, req.body(body).unwrap()).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status.as_u16(),
        expected,
        "{method} {route}: {}",
        String::from_utf8_lossy(&bytes)
    );
    if expected == 204 {
        assert!(bytes.is_empty());
        return Value::Null;
    }
    let value: Value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("expected JSON from {method} {route}: {e}"));
    if expected >= 400 {
        assert!(value["error"].is_string(), "invalid API error: {value}");
        assert_eq!(value.as_object().unwrap().len(), 1);
    }
    value
}

async fn get(app: &Router, route: &str) -> Value {
    api(app, "GET", route, None, 200).await
}
async fn post(app: &Router, route: &str, body: Value) -> Value {
    api(app, "POST", route, Some(body), 201).await
}
async fn put(app: &Router, route: &str, body: Value) -> Value {
    api(app, "PUT", route, Some(body), 200).await
}
async fn delete(app: &Router, route: &str) {
    api(app, "DELETE", route, None, 204).await;
}

async fn restore_trashed(app: &Router, kind: &str, id: i64) {
    let trash = get(app, "/api/trash").await;
    let item = trash
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == kind && item["id"] == id)
        .unwrap();
    api(
        app,
        "POST",
        &format!("/api/trash/{kind}/{id}/restore"),
        Some(json!({"revision":item["revision"]})),
        204,
    )
    .await;
}

async fn purge_trashed(app: &Router, path: &str) {
    let preview = get(app, &format!("{path}/purge-preview")).await;
    api(
        app,
        "POST",
        &format!("{path}/purge"),
        Some(json!({"confirmation":preview["confirmation"]})),
        204,
    )
    .await;
}

fn id(value: &Value) -> i64 {
    value["id"].as_i64().unwrap()
}

#[tokio::test]
async fn scoped_relationships_aliases_and_global_authors_survive_restart() {
    let fixture = Fixture::local();
    let app = fixture.router().await;
    let a = id(&post(&app, "/api/collections", json!({"name":"甲"})).await);
    let b = id(&post(&app, "/api/collections", json!({"name":"乙"})).await);
    let lists_a = format!("/api/collections/{a}/lists");
    let a1 = id(&post(&app, &lists_a, json!({"name":"工作"})).await);
    let a2 = id(&post(&app, &lists_a, json!({"name":"图像"})).await);
    let b1 = id(&post(
        &app,
        &format!("/api/collections/{b}/lists"),
        json!({"name":"外部"}),
    )
    .await);
    let tags_a = format!("/api/collections/{a}/tags");
    let t1 = id(&post(
        &app,
        &tags_a,
        json!({"name":"graphics","aliases":[{"locale":"zh-CN","value":"图形学"}]}),
    )
    .await);
    let t2 = id(&post(
        &app,
        &format!("/api/collections/{b}/tags"),
        json!({"name":"graphics","aliases":[]}),
    )
    .await);
    let empty = id(&post(&app, "/api/collections", json!({"name":"空合集"})).await);
    assert_eq!(
        put(
            &app,
            &format!("/api/collections/{empty}"),
            json!({"name":"仍为空"})
        )
        .await,
        json!({"id":empty,"name":"仍为空"})
    );
    put(&app, &format!("/api/lists/{a2}"), json!({"name":"插画"})).await;
    assert_eq!(
        get(&app, "/api/navigation").await,
        json!({"collections":[
            {"id":a,"name":"甲","lists":[{"id":a1,"name":"工作"},{"id":a2,"name":"插画"}]},
            {"id":b,"name":"乙","lists":[{"id":b1,"name":"外部"}]},
            {"id":empty,"name":"仍为空","lists":[]}
        ]})
    );

    let author = json!({"id":"hayao_miyazaki","name":"宫崎骏","url":"https://example.com/author"});
    assert_eq!(post(&app, "/api/authors", author.clone()).await, author);
    api(&app, "POST", "/api/authors", Some(author), 409).await;
    for invalid in ["Hayao", "hayao-miyazaki", "a__b", "_a", "a_", "宫崎骏"] {
        api(
            &app,
            "POST",
            "/api/authors",
            Some(json!({"id":invalid,"name":"作者","url":""})),
            400,
        )
        .await;
    }
    api(
        &app,
        "POST",
        "/api/authors",
        Some(json!({"id":"valid_author","name":"作者","url":"javascript:alert(1)"})),
        400,
    )
    .await;
    let author_route = "/api/authors/hayao_miyazaki";
    let ra = format!("/api/collections/{a}/entries");
    let rb = format!("/api/collections/{b}/entries");
    let original = json!({"title":"插画年鉴","description":"存于图书馆","card_type":"illustration",
        "links":["https://example.com/图画"],"author_ids":["hayao_miyazaki"],"list_ids":[a1,a2],"tag_ids":[t1]});
    let saved = post(&app, &ra, original.clone()).await;
    let aid = id(&saved);
    let br = post(
        &app,
        &rb,
        json!({"title":"另一合集","author_ids":["hayao_miyazaki"],"tag_ids":[t2]}),
    )
    .await;
    assert_eq!(br["card_type"], "regular");
    assert_eq!(br["description"], "");
    assert_eq!(br["links"], json!([]));
    assert_eq!(saved["author_ids"], json!(["hayao_miyazaki"]));
    assert!(saved.get("authors").is_none());
    let route = format!("/api/entries/{aid}");
    for q in [
        "GRAPHICS",
        "%E5%9B%BE%E5%BD%A2%E5%AD%A6",
        "%E5%AD%98%E4%BA%8E",
    ] {
        assert_eq!(
            get(&app, &format!("{ra}?q={q}&list_id={a2}")).await,
            json!([saved])
        );
    }
    assert_eq!(
        get(&app, &format!("{rb}?q=%E5%9B%BE%E5%BD%A2%E5%AD%A6")).await,
        json!([])
    );
    assert_eq!(get(&app, &format!("{rb}?q=graphics")).await, json!([br]));
    assert_eq!(get(&app, &format!("{ra}?q=%25")).await, json!([]));
    api(&app, "GET", &format!("{ra}?list_id={b1}"), None, 400).await;
    api(&app, "GET", &format!("{ra}?list_id=999999"), None, 404).await;

    for (key, bad) in [
        ("list_ids", json!([a1, b1])),
        ("tag_ids", json!([t1, t2])),
        ("author_ids", json!(["hayao_miyazaki", "missing_author"])),
        (
            "links",
            json!(["https://example.com/next", "data:text/html,hello"]),
        ),
    ] {
        let mut changed = original.clone();
        changed["title"] = json!("不能保存");
        changed[key] = bad;
        api(&app, "PUT", &route, Some(changed.clone()), 400).await;
        api(&app, "POST", &ra, Some(changed), 400).await;
        assert_eq!(
            get(&app, &route).await,
            saved,
            "invalid {key} partially changed the entry"
        );
    }
    assert_eq!(get(&app, &ra).await, json!([saved]));
    api(&app, "DELETE", author_route, None, 409).await;
    api(
        &app,
        "PUT",
        author_route,
        Some(json!({"id":"rename_attempt","name":"改名","url":""})),
        422,
    )
    .await;
    let renamed = json!({"id":"hayao_miyazaki","name":"新名字","url":"https://example.org/person"});
    assert_eq!(
        put(
            &app,
            author_route,
            json!({"name":renamed["name"],"url":renamed["url"]})
        )
        .await,
        renamed
    );
    assert_eq!(get(&app, "/api/authors").await, json!([renamed]));
    assert_eq!(
        get(&app, &route).await["author_ids"],
        get(&app, &rb).await[0]["author_ids"]
    );
    drop(app);

    let app = fixture.router().await;
    assert_eq!(get(&app, &route).await, saved);
    assert_eq!(
        get(&app, &tags_a).await,
        json!([{"id":t1,"name":"graphics","aliases":[{"locale":"zh-CN","value":"图形学"}]}])
    );
    delete(&app, &format!("/api/lists/{a1}")).await;
    assert_eq!(get(&app, &route).await["list_ids"], json!([a2]));
    assert_eq!(
        get(&app, &format!("{ra}?q=graphics&list_id={a2}")).await[0]["id"],
        aid
    );
    let mut no_list = original;
    no_list["list_ids"] = json!([]);
    let unlisted = put(&app, &route, no_list).await;
    assert_eq!(get(&app, &format!("{ra}?list_id={a2}")).await, json!([]));
    assert_eq!(get(&app, &ra).await, json!([unlisted]));
    assert_eq!(unlisted["description"], "存于图书馆");
    api(
        &app,
        "POST",
        &ra,
        Some(json!({"title":"不能加入已回收列表","list_ids":[a1]})),
        400,
    )
    .await;
    restore_trashed(&app, "list", a1).await;
    assert_eq!(get(&app, &format!("{ra}?list_id={a1}")).await[0]["id"], aid);
    assert_eq!(get(&app, &route).await["list_ids"], json!([a1]));
    delete(&app, &format!("/api/lists/{a1}")).await;
    purge_trashed(&app, &format!("/api/trash/list/{a1}")).await;
    assert_eq!(get(&app, &route).await["description"], "存于图书馆");
    put(
        &app,
        &format!("/api/tags/{t1}"),
        json!({"name":"graphics","aliases":[{"locale":"ja","value":"グラフィックス"}]}),
    )
    .await;
    assert_eq!(
        get(&app, &format!("{ra}?q=%E5%9B%BE%E5%BD%A2%E5%AD%A6")).await,
        json!([])
    );
    delete(&app, &format!("/api/tags/{t1}")).await;
    assert_eq!(get(&app, &route).await["tag_ids"], json!([]));
    delete(&app, &route).await;
    assert_eq!(get(&app, "/api/authors").await, json!([renamed]));
    delete(&app, &format!("/api/collections/{b}")).await;
    api(&app, "GET", &rb, None, 404).await;
    api(&app, "GET", &format!("/api/entries/{}", id(&br)), None, 404).await;
    api(&app, "DELETE", author_route, None, 409).await;
    purge_trashed(&app, &format!("/api/trash/entry/{aid}")).await;
    purge_trashed(&app, &format!("/api/trash/collection/{b}")).await;
    delete(&app, author_route).await;
}

#[tokio::test]
async fn collection_restore_preserves_independent_trash_and_rejects_old_purge_confirmation() {
    let fixture = Fixture::local();
    let app = fixture.router().await;
    let c = id(&post(&app, "/api/collections", json!({"name":"合集"})).await);
    let collection = format!("/api/collections/{c}");
    let entries = format!("{collection}/entries");
    let tags = format!("{collection}/tags");
    let l = id(&post(
        &app,
        &format!("{collection}/lists"),
        json!({"name":"已归档列表"}),
    )
    .await);
    let t = id(&post(&app, &tags, json!({"name":"分类","aliases":[]})).await);
    let active = post(
        &app,
        &entries,
        json!({"title":"保留","list_ids":[l],"tag_ids":[t]}),
    )
    .await;
    let e = id(&post(&app, &entries, json!({"title":"单独回收"})).await);
    delete(&app, &format!("/api/lists/{l}")).await;
    delete(&app, &format!("/api/entries/{e}")).await;
    let independent = get(&app, "/api/trash").await;
    let list_before = independent
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "list")
        .unwrap();
    let trash = format!("/api/trash/collection/{c}");
    api(&app, "GET", &format!("{trash}/purge-preview"), None, 409).await;
    delete(&app, &collection).await;
    assert_eq!(get(&app, "/api/navigation").await["collections"], json!([]));
    let in_trash = get(&app, "/api/trash").await;
    assert_eq!(in_trash.as_array().unwrap().len(), 1);
    assert_eq!(in_trash[0]["kind"], "collection");
    for (method, path, body) in [
        ("POST", entries.clone(), Some(json!({"title":"不可新建"}))),
        (
            "PUT",
            format!("/api/lists/{l}"),
            Some(json!({"name":"不可改名"})),
        ),
        ("DELETE", format!("/api/tags/{t}"), None),
        ("GET", format!("/api/entries/{}", id(&active)), None),
    ] {
        api(&app, method, &path, body, 404).await;
    }
    api(
        &app,
        "POST",
        &format!("/api/trash/list/{l}/restore"),
        Some(json!({"revision":list_before["revision"]})),
        409,
    )
    .await;
    let first = get(&app, &format!("{trash}/purge-preview")).await;
    assert_eq!(first["preview"]["effects"]["entries"]["count"], 2);
    assert_eq!(first["preview"]["effects"]["lists"]["count"], 1);
    restore_trashed(&app, "collection", c).await;
    assert_eq!(get(&app, "/api/trash").await, independent);
    assert_eq!(get(&app, &entries).await[0]["id"], id(&active));
    assert_eq!(get(&app, &tags).await[0]["id"], t);
    delete(&app, &collection).await;
    api(
        &app,
        "POST",
        &format!("{trash}/purge"),
        Some(json!({"confirmation":first["confirmation"]})),
        409,
    )
    .await;
    purge_trashed(&app, &trash).await;
    assert_eq!(get(&app, "/api/trash").await, json!([]));
}

#[tokio::test]
async fn v1_library_opens_without_reinterpreting_existing_titles() {
    use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

    let fixture = Fixture::local();
    tokio::fs::create_dir_all(fixture.data()).await.unwrap();
    let options = SqliteConnectOptions::new()
        .filename(fixture.data().join("library.sqlite3"))
        .create_if_missing(true);
    let mut old = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::raw_sql(include_str!("schema.sql"))
        .execute(&mut old)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO collections (id, name) VALUES (1, '早期资料');
         INSERT INTO entries (id, collection_id, title, description, card_type)
             VALUES (7, 1, '作者 - 作品', '原简介', 'illustration');
         INSERT INTO entry_links (entry_id, position, url) VALUES (7, 0, 'https://example.com/art');",
    )
    .execute(&mut old)
    .await
    .unwrap();
    old.close().await.unwrap();

    let app = fixture.router().await;
    let entry = get(&app, "/api/entries/7").await;
    assert_eq!(entry["title"], "作者 - 作品");
    assert_eq!(entry["subtitle"], "");
    assert_eq!(entry["description"], "原简介");
    assert_eq!(entry["links"], json!(["https://example.com/art"]));
    drop(app);
    let app = fixture.router().await;
    assert_eq!(get(&app, "/api/entries/7").await, entry);
}

async fn upload(app: &Router, entry: &str, name: &str, bytes: Vec<u8>) -> Value {
    let name = utf8_percent_encode(name, NON_ALPHANUMERIC);
    let response = request(
        app,
        Request::post(format!("{entry}/attachments?name={name}"))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(bytes))
            .unwrap(),
    )
    .await;
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn attachments_keep_original_bytes_allow_safe_previews_and_clean_cover_references() {
    let fixture = Fixture::local();
    let app = fixture.router().await;
    let c = id(&post(&app, "/api/collections", json!({"name":"附件"})).await);
    let entries = format!("/api/collections/{c}/entries");
    let entry = format!(
        "/api/entries/{}",
        id(&post(&app, &entries, json!({"title":"图片条目"})).await)
    );
    let other = format!(
        "/api/entries/{}",
        id(&post(&app, &entries, json!({"title":"另一个条目"})).await)
    );
    let mut portrait = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 6)
        .write_to(&mut portrait, image::ImageFormat::Png)
        .unwrap();
    let portrait = portrait.into_inner();
    let image = upload(&app, &entry, "竖图.png", portrait.clone()).await;
    let foreign = upload(&app, &other, "另一图.png", portrait.clone()).await;
    let text = upload(
        &app,
        &entry,
        "读我.txt",
        "笔记\n<b>literal</b>\n".as_bytes().to_vec(),
    )
    .await;
    let binary = [0, 255, 124, 128, 13, 10].repeat(400_000);
    let name = "../笔记—é \"原件\" %.weird";
    let file = upload(&app, &entry, name, binary.clone()).await;
    let fake_image = upload(
        &app,
        &entry,
        "伪造.png",
        b"\x89PNG\r\n\x1a\nnot an image".to_vec(),
    )
    .await;
    let html = upload(
        &app,
        &entry,
        "document.html",
        b"<!doctype html><script>0</script>".to_vec(),
    )
    .await;
    let doc = upload(&app, &entry, "document.docx", b"PK\x03\x04example".to_vec()).await;
    let psd = upload(&app, &entry, "art.psd", b"8BPS\x00\x01example".to_vec()).await;
    let cover = format!("{entry}/cover");
    assert_eq!(image["preview_kind"], "image");
    assert_eq!(text["preview_kind"], "text");
    assert_eq!(
        file,
        json!({"id":id(&file),"name":name,"preview_kind":null,"size":binary.len()})
    );
    assert_eq!(
        put(&app, &cover, json!({"attachment_id":id(&image)})).await["cover_attachment_id"],
        id(&image)
    );
    for invalid in [&foreign, &text, &fake_image] {
        api(
            &app,
            "PUT",
            &cover,
            Some(json!({"attachment_id":id(invalid)})),
            400,
        )
        .await;
    }
    api(
        &app,
        "PUT",
        &cover,
        Some(json!({"attachment_id":999999})),
        404,
    )
    .await;
    api(&app, "PUT", &cover, Some(json!({})), 422).await;
    for unsupported in [&file, &fake_image, &html, &doc, &psd] {
        assert!(unsupported["preview_kind"].is_null());
        api(
            &app,
            "GET",
            &format!("/api/attachments/{}/preview", id(unsupported)),
            None,
            415,
        )
        .await;
    }

    let attachment_dir = fixture.data().join("attachments");
    let before = std::fs::read_dir(&attachment_dir).unwrap().count();
    let broken_upload: Vec<Result<Bytes, std::io::Error>> = vec![
        Ok(Bytes::from_static(b"partial")),
        Err(std::io::Error::other("disconnect")),
    ];
    let body = Body::from_stream(futures_util::stream::iter(broken_upload));
    let bad = request(
        &app,
        Request::post(format!("{entry}/attachments?name=partial.txt"))
            .body(body)
            .unwrap(),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_dir(&attachment_dir).unwrap().count(), before);
    assert!(!fixture.data().join("笔记—é \"原件\" %.weird").exists());
    assert!(std::fs::read_dir(&attachment_dir).unwrap().all(|file| {
        file.unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".blob")
    }));

    let entry_json = put(&app, &entry, json!({"title":"仍有封面","description":"","card_type":"regular","links":[],"author_ids":[],"list_ids":[],"tag_ids":[]})).await;
    assert_eq!(entry_json["cover_attachment_id"], id(&image));
    assert_eq!(entry_json["attachments"].as_array().unwrap().len(), 7);
    drop(app);
    // Simulate the on-disk residue of an interrupted upload before the next startup.
    let abandoned = attachment_dir.join("upload-abandoned");
    std::fs::write(&abandoned, b"orphan").unwrap();
    let app = fixture.router().await;
    assert!(!abandoned.exists());
    assert_eq!(get(&app, &entry).await, entry_json);

    let download = format!("/api/attachments/{}/download", id(&file));
    let response = request(&app, Request::get(&download).body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert_eq!(
        response.headers()[header::X_CONTENT_TYPE_OPTIONS],
        "nosniff"
    );
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap();
    assert!(disposition.starts_with("attachment; filename=\""));
    let encoded = disposition.split_once("filename*=UTF-8''").unwrap().1;
    assert_eq!(percent_decode_str(encoded).decode_utf8().unwrap(), name);
    assert_eq!(
        to_bytes(response.into_body(), usize::MAX).await.unwrap(),
        binary
    );
    let response = request(
        &app,
        Request::get(&download)
            .header(header::RANGE, "bytes=1-3")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        response.headers()[header::CONTENT_RANGE],
        "bytes 1-3/2400000"
    );
    assert_eq!(
        to_bytes(response.into_body(), 8).await.unwrap(),
        &[255, 124, 128][..]
    );
    for (file, mime, bytes) in [
        (
            &text,
            "text/plain; charset=utf-8",
            "笔记\n<b>literal</b>\n".as_bytes(),
        ),
        (&image, "image/png", portrait.as_slice()),
    ] {
        let response = request(
            &app,
            Request::get(format!("/api/attachments/{}/preview", id(file)))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], mime);
        assert!(
            response.headers()[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .starts_with("inline;")
        );
        assert_eq!(
            to_bytes(response.into_body(), usize::MAX).await.unwrap(),
            bytes
        );
    }

    assert!(
        put(&app, &cover, json!({"attachment_id":null})).await["cover_attachment_id"].is_null()
    );
    put(&app, &cover, json!({"attachment_id":id(&image)})).await;
    delete(&app, &format!("/api/attachments/{}", id(&image))).await;
    assert!(get(&app, &entry).await["cover_attachment_id"].is_null());
    api(
        &app,
        "GET",
        &format!("/api/attachments/{}/preview", id(&image)),
        None,
        404,
    )
    .await;
    assert_eq!(
        std::fs::read_dir(&attachment_dir).unwrap().count(),
        before - 1
    );
    let entry_id = id(&entry_json);
    delete(&app, &entry).await;
    api(&app, "GET", &download, None, 404).await;
    api(
        &app,
        "DELETE",
        &format!("/api/attachments/{}", id(&file)),
        None,
        404,
    )
    .await;
    drop(app);
    let app = fixture.router().await;
    assert_eq!(
        std::fs::read_dir(&attachment_dir).unwrap().count(),
        before - 1
    );
    restore_trashed(&app, "entry", entry_id).await;
    let response = request(&app, Request::get(&download).body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        to_bytes(response.into_body(), usize::MAX).await.unwrap(),
        binary
    );
    delete(&app, &entry).await;
    purge_trashed(&app, &format!("/api/trash/entry/{entry_id}")).await;
    assert_eq!(std::fs::read_dir(&attachment_dir).unwrap().count(), 1);
    delete(&app, &format!("/api/collections/{c}")).await;
    purge_trashed(&app, &format!("/api/trash/collection/{c}")).await;
    assert_eq!(std::fs::read_dir(&attachment_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn static_distribution_does_not_handle_api_misses() {
    let fixture = Fixture::local();
    let dist = fixture.root.path().join("dist");
    std::fs::create_dir_all(dist.join("assets")).unwrap();
    std::fs::write(dist.join("index.html"), "<h1>本地资料库</h1>").unwrap();
    std::fs::write(dist.join("assets/app.js"), "export const version = 1;").unwrap();
    let app = fixture.router().await;
    for (path, mime, expected) in [
        ("/", "text/html", "<h1>本地资料库</h1>"),
        ("/assets/app.js", "javascript", "export const version = 1;"),
    ] {
        let res = request(&app, Request::get(path).body(Body::empty()).unwrap()).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert!(
            res.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .contains(mime)
        );
        assert_eq!(to_bytes(res.into_body(), 1000).await.unwrap(), expected);
    }
    for route in ["/api", "/api/does-not-exist", "/api/entries/999999"] {
        api(&app, "GET", route, None, 404).await;
    }
    api(&app, "POST", "/api/attachments/1/preview", None, 405).await;
    api(&app, "GET", "/api/entries/not-an-integer", None, 400).await;
}

#[derive(Default)]
struct Upstream {
    paths: Mutex<Vec<String>>,
    main_repo_seen: Notify,
    let_repo_respond: Notify,
    fail_commits: AtomicBool,
}

async fn upstream(State(state): State<Arc<Upstream>>, OriginalUri(uri): OriginalUri) -> Response {
    let path = uri.path();
    state.paths.lock().unwrap().push(path.to_owned());
    match path {
        "/repos/example/art" => {
            state.main_repo_seen.notify_one();
            if !state.fail_commits.load(Ordering::SeqCst) {
                state.let_repo_respond.notified().await;
            }
            Json(
                json!({"private":false,"stargazers_count":73,"default_branch":"release/v2",
                "pushed_at":"2025-09-10T00:00:00Z","updated_at":"2025-09-11T00:00:00Z"}),
            )
            .into_response()
        }
        "/repos/example/art/commits/release%2Fv2" => {
            if state.fail_commits.load(Ordering::SeqCst) {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            Json(json!({"commit":{"author":{"date":"2023-04-01T00:00:00Z"},"committer":{"date":"2024-04-03T11:12:13Z"}}})).into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn mock_github(state: Arc<Upstream>) -> (github::Client, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let router = Router::new().fallback(upstream).with_state(state);
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (github::Client::new(url).unwrap(), task)
}

async fn wait_for(app: &Router, route: &str, status: &str) -> Value {
    timeout(Duration::from_secs(8), async {
        loop {
            let entry = get(app, route).await;
            if entry["github"][0]["status"] == status {
                return entry;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{route} did not reach GitHub status {status}"))
}

#[tokio::test]
async fn github_refresh_is_background_deduplicated_and_preserves_the_persistent_cache_on_failure() {
    let upstream = Arc::new(Upstream::default());
    let (client, server) = mock_github(upstream.clone()).await;
    let fixture = Fixture::new(client);
    let app = fixture.router().await;
    let c = id(&post(&app, "/api/collections", json!({"name":"同步"})).await);
    let entries = format!("/api/collections/{c}/entries");
    let links = json!([
        "https://github.com/Example/ART.GIT",
        "https://github.com/example/art/blob/release/README.md",
        "https://example.net/example/art",
        "https://github.com.example.net/example/art",
        "https://github.com/topics/graphics"
    ]);
    // The HTTP mock will not finish the first request until both local writes have returned.
    let entry = timeout(
        Duration::from_secs(3),
        post(&app, &entries, json!({"title":"GitHub","links":links})),
    )
    .await
    .unwrap();
    assert_eq!(entry["links"], links);
    assert_eq!(
        entry["github"],
        json!([{"owner":"example","repo":"art","stars":null,"last_commit_at":null,"status":"pending"}])
    );
    timeout(Duration::from_secs(3), upstream.main_repo_seen.notified())
        .await
        .unwrap();
    let duplicate = timeout(
        Duration::from_secs(3),
        post(
            &app,
            &entries,
            json!({"title":"同一仓库","links":["https://www.github.com/EXAMPLE/art"]}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(duplicate["github"], entry["github"]);
    upstream.let_repo_respond.notify_one();
    let route = format!("/api/entries/{}", id(&entry));
    let duplicate_route = format!("/api/entries/{}", id(&duplicate));
    let ready = wait_for(&app, &route, "ready").await["github"].clone();
    assert_eq!(
        ready,
        json!([{"owner":"example","repo":"art","stars":73,"last_commit_at":"2024-04-03T11:12:13Z","status":"ready"}])
    );
    assert_eq!(get(&app, &duplicate_route).await["github"], ready);
    let get_repo = "/repos/example/art";
    let get_head = "/repos/example/art/commits/release%2Fv2";
    assert_eq!(&*upstream.paths.lock().unwrap(), &[get_repo, get_head]);
    drop(app);

    let running = fixture.app().await;
    let db = running.store.db.clone();
    let app = running.router(fixture.root.path().join("dist"));
    assert_eq!(get(&app, &route).await["github"], ready);
    // A new unrelated refresh finishes, proving the worker ran without refetching the fresh cache.
    let missing = post(
        &app,
        &entries,
        json!({"title":"不存在","links":["https://github.com/example/missing"]}),
    )
    .await;
    let missing_route = format!("/api/entries/{}", id(&missing));
    assert_eq!(
        wait_for(&app, &missing_route, "unavailable").await["github"],
        json!([{"owner":"example","repo":"missing","stars":null,"last_commit_at":null,"status":"unavailable"}])
    );
    let get_missing = "/repos/example/missing";
    assert_eq!(
        &*upstream.paths.lock().unwrap(),
        &[get_repo, get_head, get_missing]
    );

    upstream.fail_commits.store(true, Ordering::SeqCst);
    // Age the durable cache without replacing its data or instrumenting production time.
    sqlx::query("UPDATE github_repos SET fetched_at = unixepoch() - 86401, next_attempt_at = unixepoch() - 1 WHERE repo = 'art'")
        .execute(&db).await.unwrap();
    drop(app);
    db.close().await;
    let app = fixture.router().await;
    let mut stale = ready;
    stale[0]["status"] = json!("stale");
    assert_eq!(get(&app, &route).await["github"], stale);
    let deadline = Duration::from_secs(5);
    timeout(deadline, async {
        while upstream.paths.lock().unwrap().len() < 6 {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        &*upstream.paths.lock().unwrap(),
        &[
            get_repo,
            get_head,
            get_missing,
            get_repo,
            get_head,
            get_head
        ]
    );
    // Writes continue while offline and the failed refresh cannot fabricate or erase metric values.
    let later = post(&app, &entries, json!({"title":"仍可保存","links":links})).await;
    assert_eq!(later["github"], stale);
    // A different lookup can only finish after the failing batch is recorded. It also
    // shows that the stale repo was not immediately retried on another entry write.
    let probe = post(
        &app,
        &entries,
        json!({"title":"离线检查","links":["https://github.com/example/probe"]}),
    )
    .await;
    wait_for(&app, &format!("/api/entries/{}", id(&probe)), "unavailable").await;
    drop(app);
    let app = fixture.router().await;
    assert_eq!(get(&app, &route).await["github"], stale);
    assert_eq!(
        get(&app, &missing_route).await["github"][0]["status"],
        "unavailable"
    );
    let final_probe = post(
        &app,
        &entries,
        json!({"title":"重启检查","links":["https://github.com/example/probe-restart"]}),
    )
    .await;
    wait_for(
        &app,
        &format!("/api/entries/{}", id(&final_probe)),
        "unavailable",
    )
    .await;
    assert_eq!(
        &*upstream.paths.lock().unwrap(),
        &[
            get_repo,
            get_head,
            get_missing,
            get_repo,
            get_head,
            get_head,
            "/repos/example/probe",
            "/repos/example/probe-restart"
        ]
    );
    server.abort();
}
