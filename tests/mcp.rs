use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Method, Response, StatusCode, header};
use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "sharing/cases.rs"]
mod sharing;

const READ: &str = "read-token-only-for-this-test-000000";
const WRITE: &str = "write-token-only-for-this-test-00000";
const DELETE: &str = "delete-token-only-for-this-test-0000";
const PROTOCOL: &str = "2025-11-25";
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Server {
    _process: Process,
    data: TempDir,
    client: Client,
    mcp: String,
    web: String,
}

impl Server {
    fn start() -> Self {
        let data = tempfile::tempdir().unwrap();
        let (process, web, mcp) = Self::launch(data.path());
        Self {
            _process: process,
            data,
            client: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
            mcp,
            web,
        }
    }

    fn restart(&mut self) {
        self._process.0.kill().unwrap();
        self._process.0.wait().unwrap();
        let (process, web, mcp) = Self::launch(self.data.path());
        (self._process, self.web, self.mcp) = (process, web, mcp);
    }

    fn launch(data: &Path) -> (Process, String, String) {
        let mut child = Process(
            Command::new(env!("CARGO_BIN_EXE_personal-database"))
                .stdout(Stdio::piped())
                .env("PERSONAL_DATABASE_DATA_DIR", data)
                .env("PERSONAL_DATABASE_ADDR", "127.0.0.1:0")
                .env("PERSONAL_DATABASE_MCP_ADDR", "127.0.0.1:0")
                .env("PERSONAL_DATABASE_MCP_READ_TOKEN", READ)
                .env("PERSONAL_DATABASE_MCP_WRITE_TOKEN", WRITE)
                .env("PERSONAL_DATABASE_MCP_DELETE_TOKEN", DELETE)
                .spawn()
                .unwrap(),
        );
        let output = BufReader::new(child.0.stdout.take().unwrap());
        let mut web = None;
        let mut mcp = None;
        for line in output.lines() {
            let line = line.unwrap();
            if let Some(address) = line.strip_prefix("Personal database: ") {
                web = Some(address.to_owned());
            }
            if let Some(address) = line.strip_prefix("Personal database MCP: ") {
                mcp = Some(address.to_owned());
            }
            if web.is_some() && mcp.is_some() {
                break;
            }
        }
        (child, web.expect("Web address"), mcp.expect("MCP address"))
    }

    fn rpc(&self, method: &str, params: Value) -> reqwest::RequestBuilder {
        self.client
            .post(&self.mcp)
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("MCP-Protocol-Version", PROTOCOL)
            .json(&json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params}))
    }

    async fn result(&self, token: &str, method: &str, params: Value) -> Value {
        let response = self
            .rpc(method, params)
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        let status = response.status();
        let reply: Value = response.json().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{reply}");
        assert!(reply.get("result").is_some(), "{reply}");
        reply["result"].clone()
    }

    async fn tool_result(&self, token: &str, name: &str, arguments: Value) -> Value {
        self.result(
            token,
            "tools/call",
            json!({"name":name,"arguments":arguments}),
        )
        .await
    }

    async fn tool(&self, token: &str, name: &str, arguments: Value) -> Value {
        let result = self.tool_result(token, name, arguments).await;
        assert_ne!(result["isError"], true, "{name}: {result}");
        result["structuredContent"].clone()
    }

    async fn tool_error(&self, token: &str, name: &str, arguments: Value, code: &str) {
        let result = self.tool_result(token, name, arguments).await;
        assert_eq!(result["isError"], true, "{name}: {result}");
        assert_eq!(
            result["structuredContent"]["code"], code,
            "{name}: {result}"
        );
    }

    async fn create_entry(&self, title: &str) -> (i64, i64) {
        let collection = self
            .tool(WRITE, "create_collection", json!({"name":"Reference"}))
            .await;
        let collection_id = id(&collection);
        let entry = self
            .tool(
                WRITE,
                "create_entry",
                json!({"collection_id":collection_id,"entry":{"title":title}}),
            )
            .await;
        (collection_id, id(&entry))
    }

    async fn web(&self, method: Method, path: &str, payload: Value) -> Response {
        self.client
            .request(method, format!("{}/api{path}", self.web))
            .json(&payload)
            .send()
            .await
            .unwrap()
    }

    fn transfer(&self, method: Method, token: &str, ticket: &Value) -> reqwest::RequestBuilder {
        let mut url = reqwest::Url::parse(&self.mcp).unwrap();
        url.set_path(ticket["path"].as_str().unwrap());
        self.client.request(method, url).bearer_auth(token).header(
            ticket["ticket_header"].as_str().unwrap(),
            ticket["ticket"].as_str().unwrap(),
        )
    }
}

fn id(result: &Value) -> i64 {
    result["item"]["id"].as_i64().unwrap()
}

#[tokio::test]
async fn authenticated_discovery_and_dispatch_respect_token_scopes() {
    let server = Server::start();
    let initialize = || {
        server.rpc("initialize", json!({"protocolVersion":PROTOCOL,"capabilities":{},"clientInfo":{"name":"test","version":"1"}}))
    };
    let response = initialize().send().await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[header::WWW_AUTHENTICATE], "Bearer");
    for (key, value) in [
        (header::ORIGIN, "https://not-local.example"),
        (header::HOST, "not-local.example"),
    ] {
        assert_eq!(
            initialize()
                .header(key, value)
                .bearer_auth(READ)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    let response = initialize().bearer_auth(READ).send().await.unwrap();
    let reply: Value = response.error_for_status().unwrap().json().await.unwrap();
    assert_eq!(reply["result"]["serverInfo"]["name"], "personal-database");

    for (token, discover_write, discover_delete) in [
        (READ, false, false),
        (WRITE, true, false),
        (DELETE, true, true),
    ] {
        let result = server.result(token, "tools/list", json!({})).await;
        let tools = result["tools"].as_array().unwrap();
        let has = |name: &str| tools.iter().any(|tool| tool["name"] == name);
        assert!(has("search_entries"));
        assert_eq!(has("create_collection"), discover_write);
        assert_eq!(has("delete_object"), discover_delete);
        assert_eq!(has("start_library_import"), discover_write);
        assert_eq!(has("confirm_library_import"), discover_write);
    }
    server
        .tool_error(
            READ,
            "create_collection",
            json!({"name":"Blocked"}),
            "forbidden",
        )
        .await;
    let collection = server
        .tool(WRITE, "create_collection", json!({"name":"Allowed"}))
        .await;
    server
        .tool_error(
            WRITE,
            "preview_delete",
            json!({"target":{"kind":"collection","id":id(&collection)}}),
            "forbidden",
        )
        .await;
    assert_eq!(
        server.tool(READ, "get_navigation", json!({})).await["collections"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn patch_and_delete_observe_web_changes_to_the_same_library() {
    let server = Server::start();
    let (collection_id, entry_id) = server.create_entry("Original").await;
    let list = server
        .tool(
            WRITE,
            "create_list",
            json!({"collection_id":collection_id,"name":"Reading"}),
        )
        .await;
    let tag = server.tool(WRITE, "create_tag", json!({"collection_id":collection_id,"name":"graphics","aliases":[{"locale":"zh-CN","value":"图形学"}]})).await;
    let initial = server.tool(READ, "get_entry", json!({"id":entry_id})).await;
    let path = format!("/entries/{entry_id}");
    assert_eq!(server.web(Method::PUT, &path, json!({"title":"Web title","subtitle":"Subtitle","description":"Web text",
        "card_type":"regular","links":["https://example.org"],"author_ids":[],"list_ids":[id(&list)],"tag_ids":[id(&tag)]})).await.status(), StatusCode::OK);
    server.tool_error(WRITE, "update_entry", json!({"id":entry_id,"if_version":initial["version"],"patch":{"description":"Old version"}}), "conflict").await;

    let current = server.tool(READ, "get_entry", json!({"id":entry_id})).await;
    let outside = server
        .tool(WRITE, "create_collection", json!({"name":"Outside"}))
        .await;
    let outside_list = server
        .tool(
            WRITE,
            "create_list",
            json!({"collection_id":id(&outside),"name":"Outside list"}),
        )
        .await;
    server.tool_error(WRITE, "update_entry", json!({"id":entry_id,"if_version":current["version"],"patch":{"list_ids":[id(&outside_list)]}}), "invalid_argument").await;
    let updated = server.tool(WRITE, "update_entry", json!({"id":entry_id,"if_version":current["version"],"patch":{"description":"MCP text","links":[]}})).await;
    assert_eq!(updated["item"]["links"], json!([]));
    let web: Value = server
        .web(Method::GET, &path, Value::Null)
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(web["title"], "Web title");
    assert_eq!(web["description"], "MCP text");
    assert_eq!(web["list_ids"], json!([id(&list)]));

    let new_entry = server
        .tool(
            WRITE,
            "create_entry",
            json!({"collection_id":collection_id,"entry":{"title":"Second","tag_ids":[id(&tag)]}}),
        )
        .await;
    let page = json!({"collection_id":collection_id,"q":"图形学","limit":1});
    let first = server.tool(READ, "search_entries", page.clone()).await;
    assert_eq!(first["items"][0]["id"], entry_id);
    let mut page = page;
    page["after_id"] = first["next_after_id"].clone();
    let second = server.tool(READ, "search_entries", page).await;
    assert_eq!(second["items"][0]["id"], id(&new_entry));
    assert!(second["next_after_id"].is_null());

    let target = json!({"target":{"kind":"collection","id":collection_id}});
    let preview = server.tool(DELETE, "preview_delete", target.clone()).await;
    assert_eq!(preview["preview"]["action"], "move_to_trash");
    assert_eq!(preview["preview"]["effects"]["entries"]["count"], 2);
    // Swap an affected ID without changing the count. A count-only check would wrongly delete the replacement.
    assert_eq!(
        server
            .web(
                Method::DELETE,
                &format!("/entries/{}", id(&new_entry)),
                Value::Null
            )
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        server
            .web(
                Method::POST,
                &format!("/collections/{collection_id}/entries"),
                json!({"title":"Replacement"})
            )
            .await
            .status(),
        StatusCode::CREATED
    );
    server
        .tool_error(
            DELETE,
            "delete_object",
            json!({"confirmation":preview["confirmation"]}),
            "conflict",
        )
        .await;
    let preview = server.tool(DELETE, "preview_delete", target).await;
    let confirmed = json!({"confirmation":preview["confirmation"]});
    server
        .tool(DELETE, "delete_object", confirmed.clone())
        .await;
    server
        .tool_error(DELETE, "delete_object", confirmed, "forbidden")
        .await;
    assert_eq!(
        server.web(Method::GET, &path, Value::Null).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn attachment_transfers_preserve_bytes_and_enforce_ticket_and_size() {
    let server = Server::start();
    let (_, entry_id) = server.create_entry("Bytes").await;
    let cover = server
        .tool(
            WRITE,
            "upload_attachment",
            json!({"entry_id":entry_id,"name":"cover.png","base64":PNG}),
        )
        .await;
    assert_eq!(
        server
            .tool(READ, "read_attachment", json!({"id":id(&cover)}))
            .await["base64"],
        PNG
    );
    let entry = server.tool(READ, "get_entry", json!({"id":entry_id})).await;
    let updated = server
        .tool(
            WRITE,
            "set_cover",
            json!({"entry_id":entry_id,"attachment_id":id(&cover),"if_version":entry["version"]}),
        )
        .await;
    assert_eq!(updated["item"]["cover_attachment_id"], id(&cover));

    let bytes = (0..300 * 1024)
        .map(|index| (index % 251) as u8)
        .collect::<Vec<_>>();
    let request = json!({"entry_id":entry_id,"name":"original.bin","size":bytes.len()});
    let oversized = STANDARD.encode(&bytes);
    server
        .tool_error(
            WRITE,
            "upload_attachment",
            json!({"entry_id":entry_id,"name":"original.bin","base64":oversized}),
            "too_large",
        )
        .await;
    let upload = server
        .tool(WRITE, "prepare_attachment_upload", request.clone())
        .await;
    assert_eq!(
        server
            .transfer(Method::PUT, WRITE, &upload)
            .body("too short")
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    let upload = server
        .tool(WRITE, "prepare_attachment_upload", request)
        .await;
    assert_eq!(
        server
            .transfer(Method::PUT, DELETE, &upload)
            .body(bytes.clone())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = server
        .transfer(Method::PUT, WRITE, &upload)
        .body(bytes.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let attachment = response.json::<Value>().await.unwrap()["id"].clone();
    server
        .tool_error(
            READ,
            "read_attachment",
            json!({"id":attachment}),
            "too_large",
        )
        .await;
    let download = server
        .tool(
            READ,
            "prepare_attachment_download",
            json!({"id":attachment}),
        )
        .await;
    let response = server
        .transfer(Method::GET, READ, &download)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(response.bytes().await.unwrap().as_ref(), bytes);
    assert_eq!(
        server
            .transfer(Method::GET, READ, &download)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let items = server
        .tool(READ, "list_attachments", json!({"id":entry_id}))
        .await;
    assert_eq!(items["items"].as_array().unwrap().len(), 2);
    // Issue a valid ticket before the move. Redemption must recheck visibility.
    let pending_download = server
        .tool(
            READ,
            "prepare_attachment_download",
            json!({"id":attachment}),
        )
        .await;

    let preview = server
        .tool(
            DELETE,
            "preview_delete",
            json!({"target":{"kind":"entry","id":entry_id}}),
        )
        .await;
    assert_eq!(preview["preview"]["effects"]["attachments"]["count"], 2);
    server
        .tool(
            DELETE,
            "delete_object",
            json!({"confirmation":preview["confirmation"]}),
        )
        .await;
    assert_eq!(
        server
            .transfer(Method::GET, READ, &pending_download)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    server
        .tool_error(
            READ,
            "list_attachments",
            json!({"id":entry_id}),
            "not_found",
        )
        .await;
    assert_eq!(
        std::fs::read_dir(server.data.path().join("attachments"))
            .unwrap()
            .count(),
        2
    );
}
