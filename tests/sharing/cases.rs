use std::{io::Write, time::Instant};

use rawzip::{CompressionMethod, ZipArchiveWriter};
use sha2::{Digest, Sha256};

use super::*;

fn descriptor(name: &str, data: &[u8]) -> Value {
    let digest: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json!({"name":name, "size":data.len(), "sha256":digest})
}

async fn web_json(
    server: &Server,
    method: Method,
    path: &str,
    data: Value,
    status: StatusCode,
) -> Value {
    let response = server.web(method, path, data).await;
    let actual = response.status();
    let text = response.text().await.unwrap();
    assert_eq!(actual, status, "{path}: {text}");
    serde_json::from_str(&text).unwrap()
}

async fn get_task(server: &Server, id: &str) -> Value {
    web_json(
        server,
        Method::GET,
        &format!("/share/tasks/{id}"),
        Value::Null,
        StatusCode::OK,
    )
    .await
}

async fn await_task(server: &Server, id: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let task = get_task(server, id).await;
        if wanted(&task) {
            return task;
        }
        assert!(
            Instant::now() < deadline
                && !matches!(
                    task["status"].as_str().unwrap(),
                    "failed" | "completed" | "duplicate" | "expired"
                ),
            "unexpected task: {task}"
        );
        tokio::time::sleep(Duration::from_millis(12)).await;
    }
}

fn raw_chunk(
    server: &Server,
    mcp: bool,
    path: &str,
    size: usize,
    start: usize,
    data: Vec<u8>,
) -> reqwest::RequestBuilder {
    let mut origin = reqwest::Url::parse(if mcp { &server.mcp } else { &server.web }).unwrap();
    origin.set_path(path);
    server
        .client
        .put(origin)
        .header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", start + data.len() - 1),
        )
        .body(data)
}

async fn upload_for_web(server: &Server, name: &str, data: Vec<u8>) -> String {
    let task = web_json(
        server,
        Method::POST,
        "/share/imports",
        descriptor(name, &data),
        StatusCode::CREATED,
    )
    .await;
    let id = task["id"].as_str().unwrap().to_owned();
    raw_chunk(
        server,
        false,
        &format!("/api/share/imports/{id}/upload"),
        data.len(),
        0,
        data,
    )
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    id
}

async fn navigation(server: &Server) -> Value {
    web_json(
        server,
        Method::GET,
        "/navigation",
        Value::Null,
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn web_zip_resumes_over_mcp_and_imports_only_visible_data_without_overwriting() {
    let mut source = Server::start();
    let refs = source
        .tool(WRITE, "create_collection", json!({"name":"Reference"}))
        .await;
    let col = id(&refs);
    let list = source
        .tool(
            WRITE,
            "create_list",
            json!({"collection_id":col,"name":"Keep"}),
        )
        .await;
    let hidden = source
        .tool(
            WRITE,
            "create_list",
            json!({"collection_id":col,"name":"Hidden"}),
        )
        .await;
    let tag = source
        .tool(
            WRITE,
            "create_tag",
            json!({"collection_id":col,"name":"art","aliases":[{"locale":"zh-CN","value":"插画"}]}),
        )
        .await;
    for (author_id, name) in [("artist", "Original Artist"), ("same", "Same Author")] {
        source
            .tool(WRITE, "create_author", json!({"id":author_id,"name":name}))
            .await;
    }
    let entry = source.tool(WRITE, "create_entry", json!({"collection_id":col,"entry":{
        "title":"Poster","subtitle":"First edition","description":"Sample description","card_type":"illustration",
        "author_ids":["artist","same"],"tag_ids":[id(&tag)],"list_ids":[id(&list),id(&hidden)],"links":["https://example.org/poster"]
    }})).await;
    let entry_id = id(&entry);
    let image = source
        .tool(
            WRITE,
            "upload_attachment",
            json!({"entry_id":entry_id,"name":"封面.png","base64":PNG}),
        )
        .await;
    source
        .tool(
            WRITE,
            "upload_attachment",
            json!({"entry_id":entry_id,"name":"空.bin","base64":""}),
        )
        .await;
    // More attachments than one wave of parallel opens, with different bytes
    // of equal length so mispaired handles cannot pass a size-only check.
    let originals: Vec<_> = (0..12u8)
        .map(|i| (format!("extra-{i}.bin"), STANDARD.encode([i; 4096])))
        .collect();
    for (name, bytes) in &originals {
        source
            .tool(
                WRITE,
                "upload_attachment",
                json!({"entry_id":entry_id,"name":name,"base64":bytes}),
            )
            .await;
    }
    let version = source.tool(READ, "get_entry", json!({"id":entry_id})).await;
    source
        .tool(
            WRITE,
            "set_cover",
            json!({"entry_id":entry_id,"attachment_id":id(&image),"if_version":version["version"]}),
        )
        .await;
    let recycled = source
        .tool(
            WRITE,
            "create_entry",
            json!({"collection_id":col,"entry":{"title":"Recycled"}}),
        )
        .await;
    let recycled_collection = source
        .tool(
            WRITE,
            "create_collection",
            json!({"name":"Recycled collection"}),
        )
        .await;
    for path in [
        format!("/lists/{}", id(&hidden)),
        format!("/entries/{}", id(&recycled)),
        format!("/collections/{}", id(&recycled_collection)),
    ] {
        assert_eq!(
            source
                .web(Method::DELETE, &path, Value::Null)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
    }

    let exported = web_json(
        &source,
        Method::POST,
        "/share/exports",
        json!({}),
        StatusCode::ACCEPTED,
    )
    .await;
    let export = exported["id"].as_str().unwrap();
    let complete = await_task(&source, export, |task| task["status"] == "completed").await;
    let download = format!("/api/share/exports/{export}/download");
    let first = source
        .client
        .get(format!("{}{download}", source.web))
        .header(header::RANGE, "bytes=0-63")
        .send()
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        first.headers()[header::CONTENT_RANGE],
        format!("bytes 0-63/{}", complete["size"])
    );
    let etag = first.headers()[header::ETAG].clone();
    let mut file = first.bytes().await.unwrap().to_vec();
    source.restart();
    let tail = source
        .client
        .get(format!("{}{download}", source.web))
        .header(header::RANGE, "bytes=64-")
        .header(header::IF_RANGE, etag.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(tail.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.headers()[header::ETAG], etag);
    file.extend_from_slice(&tail.bytes().await.unwrap());
    assert_eq!(file.len() as u64, complete["size"].as_u64().unwrap());
    let zip = rawzip::ZipArchive::from_slice(file.as_slice()).unwrap();
    let mut directory = zip.entries();
    let mut compressed_originals = 0;
    while let Some(member) = directory.next_entry().unwrap() {
        assert_eq!(member.compression_method(), CompressionMethod::DEFLATE);
        if member.uncompressed_size_hint() == 4096 {
            assert!(member.compressed_size_hint() < member.uncompressed_size_hint());
            compressed_originals += 1;
        }
    }
    assert_eq!(compressed_originals, originals.len());

    let mut target = Server::start();
    let (existing, _) = target.create_entry("Keep local entry").await;
    target
        .tool(
            WRITE,
            "create_author",
            json!({"id":"artist","name":"Local Artist"}),
        )
        .await;
    target
        .tool(
            WRITE,
            "create_author",
            json!({"id":"same","name":"Same Author"}),
        )
        .await;
    let desc = descriptor("from-friend.zip", &file);
    target
        .tool_error(READ, "start_library_import", desc.clone(), "forbidden")
        .await;
    let start = target
        .tool(WRITE, "start_library_import", desc.clone())
        .await;
    let task_id = start["task"]["id"].as_str().unwrap();
    let path = start["upload"]["path"].as_str().unwrap();
    let split = file.len() / 2;
    for (credential, status) in [
        (READ, StatusCode::FORBIDDEN),
        (DELETE, StatusCode::NOT_FOUND),
        (WRITE, StatusCode::OK),
    ] {
        assert_eq!(
            raw_chunk(&target, true, path, file.len(), 0, file[..split].to_vec())
                .bearer_auth(credential)
                .send()
                .await
                .unwrap()
                .status(),
            status
        );
    }
    target.restart();
    let after = target
        .tool(WRITE, "get_library_import", json!({"task_id":task_id}))
        .await;
    assert_eq!(after["task"]["uploaded_bytes"], split);
    assert_eq!(after["task"]["progress"]["done"], split);
    let retry = raw_chunk(&target, true, path, file.len(), 0, file[..split].to_vec())
        .bearer_auth(WRITE)
        .send()
        .await
        .unwrap();
    assert_eq!(retry.status(), StatusCode::CONFLICT);
    raw_chunk(
        &target,
        true,
        path,
        file.len(),
        split,
        file[split..].to_vec(),
    )
    .bearer_auth(WRITE)
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    let first = await_task(&target, task_id, |t| t["status"] == "awaiting_confirmation").await;
    assert_eq!(
        first["preview"]["counts"],
        json!({"collections":1,"lists":1,"tags":1,"authors":2,"entries":1,"attachments":14})
    );
    assert_eq!(first["preview"]["remapped_authors"], 1);
    assert_eq!(first["preview"]["reused_authors"], 1);
    target.restart();
    assert_eq!(
        get_task(&target, task_id).await["preview"],
        first["preview"]
    );
    assert_eq!(
        navigation(&target).await["collections"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    target
        .tool(
            WRITE,
            "create_collection",
            json!({"name":"Reference（导入）"}),
        )
        .await;
    let approval = |t: &Value| json!({"task_id":task_id,"preview_id":t["preview"]["id"]});
    target
        .tool(WRITE, "confirm_library_import", approval(&first))
        .await;
    let latest = await_task(&target, task_id, |t| {
        t["status"] == "awaiting_confirmation" && t["preview"]["id"] != first["preview"]["id"]
    })
    .await;
    assert_eq!(
        latest["preview"]["collection_examples"][0]["to"],
        "Reference（导入 2）"
    );
    target
        .tool_error(
            WRITE,
            "confirm_library_import",
            approval(&first),
            "conflict",
        )
        .await;
    target
        .tool(WRITE, "confirm_library_import", approval(&latest))
        .await;
    await_task(&target, task_id, |t| t["status"] == "completed").await;
    let nav = navigation(&target).await;
    let imported = &nav["collections"][2];
    assert_eq!(imported["name"], "Reference（导入 2）");
    assert_eq!(imported["lists"][0]["name"], "Keep");
    let col = imported["id"].as_i64().unwrap();
    let items = web_json(
        &target,
        Method::GET,
        &format!("/collections/{col}/entries?q=插画"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let item = &items[0];
    assert_eq!(item["title"], "Poster");
    assert_eq!(item["subtitle"], "First edition");
    assert_eq!(item["card_type"], "illustration");
    assert_eq!(item["description"], "Sample description");
    assert_eq!(item["author_ids"], json!(["artist_imported", "same"]));
    assert_eq!(item["list_ids"], json!([imported["lists"][0]["id"]]));
    assert_eq!(item["links"], json!(["https://example.org/poster"]));
    let cover = item["cover_attachment_id"].as_i64().unwrap();
    assert_eq!(item["attachments"][0]["name"], "封面.png");
    assert_eq!(item["attachments"][0]["id"], cover);
    assert_eq!(
        target
            .tool(READ, "read_attachment", json!({"id":cover}))
            .await["base64"],
        PNG
    );
    assert_eq!(item["attachments"][1]["size"], 0);
    for (attachment, (name, bytes)) in item["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .skip(2)
        .zip(&originals)
    {
        assert_eq!(&attachment["name"], name);
        assert_eq!(
            &target
                .tool(READ, "read_attachment", json!({"id":attachment["id"]}))
                .await["base64"],
            bytes
        );
    }
    assert_eq!(
        target
            .tool(READ, "get_author", json!({"id":"artist"}))
            .await["item"]["name"],
        "Local Artist"
    );
    let existing_entries = target
        .tool(READ, "search_entries", json!({"collection_id":existing}))
        .await;
    assert_eq!(existing_entries["items"][0]["title"], "Keep local entry");

    target.restart();
    let duplicate = upload_for_web(&target, "renamed-same-archive.zip", file).await;
    await_task(&target, &duplicate, |t| t["status"] == "duplicate").await;
    assert_eq!(navigation(&target).await, nav);
}

fn zip(version: u32, entries: Vec<Value>, file: Option<&[u8]>) -> Vec<u8> {
    let mut zip = ZipArchiveWriter::new(Vec::new());
    let manifest = json!({"format":"personal-database-share","version":version,"authors":[],
        "collections":[{"id":1,"name":"From ZIP","lists":[],"tags":[],"entries":entries}]
    });
    for (name, data) in std::iter::once(("manifest.json", manifest.to_string().into_bytes()))
        .chain(file.map(|bytes| ("files/99", bytes.to_vec())))
    {
        let (mut entry, config) = zip
            .new_file(name)
            .compression_method(CompressionMethod::STORE)
            .start()
            .unwrap();
        let mut writer = config.wrap(&mut entry);
        writer.write_all(&data).unwrap();
        let (_, desc) = writer.finish().unwrap();
        entry.finish(desc).unwrap();
    }
    zip.finish().unwrap()
}

fn plain_entry(id: usize, files: Value) -> Value {
    json!({"id":id,"content":{"title":format!("Entry {id}"),"subtitle":"","description":"","card_type":"regular",
        "links":[],"author_ids":[],"list_ids":[],"tag_ids":[]},"attachments":files,"cover_attachment_id":null})
}

#[tokio::test]
async fn cannot_publish_a_bad_share_zip_or_its_files() {
    let server = Server::start();
    let nav = navigation(&server).await;
    let payload = b"sample original bytes for CRC";
    let entry = || plain_entry(1, json!([{"id":99,"name":"blob.bin","size":payload.len()}]));
    let mut corrupt = zip(1, vec![entry()], Some(payload));
    let position = corrupt
        .windows(payload.len())
        .position(|slice| slice == payload)
        .unwrap();
    corrupt[position] ^= 1;
    for (file, message) in [
        (zip(42, Vec::new(), None), "version"),
        (zip(1, vec![entry()], None), "do not match"),
        (corrupt, "checksum"),
    ] {
        let id = upload_for_web(&server, "bad.zip", file).await;
        let task = await_task(&server, &id, |t| t["status"] == "failed").await;
        assert!(
            task["error"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains(message),
            "{task}"
        );
        assert_eq!(navigation(&server).await, nav);
        assert_eq!(
            std::fs::read_dir(server.data.path().join("attachments"))
                .unwrap()
                .count(),
            0
        );
        let wrong = server
            .web(
                Method::POST,
                &format!("/share/imports/{id}/confirm"),
                json!({"preview_id":"wrong"}),
            )
            .await;
        assert_eq!(wrong.status(), StatusCode::CONFLICT);
    }
}

#[tokio::test]
async fn crash_during_import_replays_only_uncommitted_work() {
    let mut server = Server::start();
    let asset = b"durable original";
    let count = 3_000;
    let entries = (1..=count)
        .map(|id| {
            plain_entry(
                id,
                if id == 1 {
                    json!([{"id":99,"name":"file.bin","size":asset.len()}])
                } else {
                    json!([])
                },
            )
        })
        .collect();
    let task_id = upload_for_web(&server, "many-entries.zip", zip(1, entries, Some(asset))).await;
    let pending = await_task(&server, &task_id, |t| {
        t["status"] == "awaiting_confirmation"
    })
    .await;
    web_json(
        &server,
        Method::POST,
        &format!("/share/imports/{task_id}/confirm"),
        json!({"preview_id":pending["preview"]["id"]}),
        StatusCode::ACCEPTED,
    )
    .await;
    await_task(&server, &task_id, |t| {
        t["status"] == "importing"
            && t["progress"]["done"]
                .as_u64()
                .is_some_and(|done| (10..1000).contains(&done))
    })
    .await;
    server.restart();
    await_task(&server, &task_id, |t| t["status"] == "completed").await;
    let nav = navigation(&server).await;
    let nav = nav["collections"].as_array().unwrap();
    assert_eq!(nav.len(), 1);
    let id = nav[0]["id"].as_i64().unwrap();
    let rows = web_json(
        &server,
        Method::GET,
        &format!("/collections/{id}/entries"),
        Value::Null,
        StatusCode::OK,
    )
    .await;
    assert_eq!(rows.as_array().unwrap().len(), count);
    assert_eq!(
        std::fs::read_dir(server.data.path().join("attachments"))
            .unwrap()
            .count(),
        1
    );
}
