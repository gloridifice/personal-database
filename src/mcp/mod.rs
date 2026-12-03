//! Local, authenticated MCP and attachment transfer listener.
mod tools;

use std::{
    collections::HashMap,
    env,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, ensure};
use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    App,
    api::{Error, Segment},
    attachments,
    library::Target,
    share,
};

const INLINE_MAX: usize = 256 * 1024;
const UPLOAD_MAX: i64 = 1024 * 1024 * 1024;
const TICKET_LIFETIME: Duration = Duration::from_secs(300);
const MAX_PENDING_TICKETS: usize = 256;
const TRANSFER_PATH: &str = "/mcp/transfer";
const SHARE_UPLOAD_PATH: &str = "/mcp/share/imports";
const TICKET_HEADER: &str = "x-personal-database-ticket";

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum Access {
    Read,
    Write,
    Delete,
}

impl Access {
    fn share_owner(self) -> Result<share::Owner, Error> {
        match self {
            Self::Read => Err(Error::new(
                StatusCode::FORBIDDEN,
                "share import requires write access",
            )),
            Self::Write => Ok(share::Owner::McpWrite),
            Self::Delete => Ok(share::Owner::McpDelete),
        }
    }
}

struct Credentials(Vec<([u8; 32], Access)>);

pub(crate) struct Config {
    pub(crate) addr: SocketAddr,
    credentials: Credentials,
}

impl Config {
    pub(crate) fn from_env() -> anyhow::Result<Option<Self>> {
        let Some(addr) = env::var_os("PERSONAL_DATABASE_MCP_ADDR") else {
            return Ok(None);
        };
        let addr: SocketAddr = addr
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid PERSONAL_DATABASE_MCP_ADDR"))?
            .parse()
            .context("invalid PERSONAL_DATABASE_MCP_ADDR")?;
        ensure!(
            addr.ip().is_loopback(),
            "PERSONAL_DATABASE_MCP_ADDR must be a loopback address"
        );
        let mut credentials = Vec::new();
        for (access, key) in [
            (Access::Read, "PERSONAL_DATABASE_MCP_READ_TOKEN"),
            (Access::Write, "PERSONAL_DATABASE_MCP_WRITE_TOKEN"),
            (Access::Delete, "PERSONAL_DATABASE_MCP_DELETE_TOKEN"),
        ] {
            let token = match env::var(key) {
                Ok(token) => token,
                Err(env::VarError::NotPresent) => continue,
                Err(_) => anyhow::bail!("invalid {key}"),
            };
            ensure!(
                (32..=256).contains(&token.len())
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b)),
                "{key} must contain 32–256 bearer-token characters"
            );
            let digest = hash_token(&token);
            ensure!(
                !credentials.iter().any(|(hash, _)| *hash == digest),
                "MCP tokens must be distinct"
            );
            credentials.push((digest, access));
        }
        ensure!(
            !credentials.is_empty(),
            "enabling MCP requires at least one PERSONAL_DATABASE_MCP_*_TOKEN"
        );
        Ok(Some(Self {
            addr,
            credentials: Credentials(credentials),
        }))
    }

    pub(crate) fn router(self, app: App, local_addr: SocketAddr) -> Router {
        let server = Server {
            app,
            tickets: Arc::default(),
        };
        let security = Arc::new(Security {
            credentials: self.credentials,
            address: local_addr.to_string(),
            localhost: format!("localhost:{}", local_addr.port()),
        });
        let rpc = StreamableHttpService::new(
            {
                let server = server.clone();
                move || Ok(server.clone())
            },
            Arc::new(LocalSessionManager::default()),
            StreamableHttpServerConfig::default()
                .with_allowed_hosts([security.address.clone(), security.localhost.clone()])
                .enforce_origin_validation()
                .with_legacy_session_mode(false)
                .with_json_response(true)
                .with_max_request_body_bytes(512 * 1024),
        );
        Router::new()
            .route_service("/mcp", rpc)
            .route(TRANSFER_PATH, get(download).put(upload))
            .route(
                &format!("{SHARE_UPLOAD_PATH}/{{id}}/upload"),
                put(share_upload),
            )
            .with_state(server)
            .route_layer(middleware::from_fn_with_state(security, authorize))
    }
}

fn hash_token(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

struct Security {
    credentials: Credentials,
    address: String,
    localhost: String,
}

async fn authorize(
    State(security): State<Arc<Security>>,
    mut request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let valid_host =
        |host: &str| host == security.address || host.eq_ignore_ascii_case(&security.localhost);
    if headers.contains_key(header::ORIGIN)
        || !header_value(headers, header::HOST.as_str()).is_some_and(valid_host)
        || request
            .uri()
            .authority()
            .is_some_and(|authority| !valid_host(authority.as_str()))
    {
        return Error::new(StatusCode::FORBIDDEN, "unapproved Host or Origin").into_response();
    }
    let access = header_value(headers, header::AUTHORIZATION.as_str())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, token)| {
            scheme.eq_ignore_ascii_case("Bearer") && (32..=256).contains(&token.len())
        })
        .and_then(|(_, token)| {
            let actual = hash_token(token);
            security
                .credentials
                .0
                .iter()
                .fold(None, |matched, (expected, access)| {
                    if bool::from(actual.ct_eq(expected)) {
                        Some(*access)
                    } else {
                        matched
                    }
                })
        });
    if let Some(access) = access {
        request.extensions_mut().insert(access);
        let mut response = next.run(request).await;
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
        response
    } else {
        (
            [(header::WWW_AUTHENTICATE, "Bearer")],
            Error::new(StatusCode::UNAUTHORIZED, "a valid bearer token is required"),
        )
            .into_response()
    }
}

fn header_value<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let values = headers.get_all(key);
    let mut values = values.iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

#[derive(Clone)]
struct Server {
    app: App,
    tickets: Arc<Mutex<HashMap<Uuid, Ticket>>>,
}

struct Ticket {
    access: Access,
    expires: Instant,
    grant: Grant,
}

enum Grant {
    Delete(Target, String),
    Download(i64),
    Upload {
        entry_id: i64,
        name: String,
        size: i64,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Delete,
    Download,
    Upload,
}

impl Grant {
    fn operation(&self) -> Operation {
        match self {
            Self::Delete(..) => Operation::Delete,
            Self::Download(_) => Operation::Download,
            Self::Upload { .. } => Operation::Upload,
        }
    }
}

impl Server {
    fn issue(&self, access: Access, grant: Grant) -> Result<Uuid, Error> {
        let mut pending = self.tickets.lock().map_err(Error::internal)?;
        let now = Instant::now();
        pending.retain(|_, ticket| ticket.expires > now);
        if pending.len() >= MAX_PENDING_TICKETS {
            return Err(Error::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too many outstanding tickets",
            ));
        }
        let id = Uuid::new_v4();
        pending.insert(
            id,
            Ticket {
                access,
                grant,
                expires: now + TICKET_LIFETIME,
            },
        );
        Ok(id)
    }

    fn redeem(&self, access: Access, ticket: &str, operation: Operation) -> Result<Grant, Error> {
        let invalid = || {
            Error::new(
                StatusCode::FORBIDDEN,
                "invalid, expired, or already used ticket",
            )
        };
        let id = Uuid::parse_str(ticket).map_err(|_| invalid())?;
        let mut pending = self.tickets.lock().map_err(Error::internal)?;
        let now = Instant::now();
        pending.retain(|_, ticket| ticket.expires > now);
        if pending
            .get(&id)
            .is_some_and(|ticket| access == ticket.access && operation == ticket.grant.operation())
        {
            return pending
                .remove(&id)
                .map(|ticket| ticket.grant)
                .ok_or_else(invalid);
        }
        Err(invalid())
    }

    fn issue_transfer(&self, access: Access, grant: Grant, method: &str) -> Result<Value, Error> {
        Ok(
            json!({"path": TRANSFER_PATH, "method": method, "ticket_header": TICKET_HEADER,
            "ticket": self.issue(access, grant)?.to_string(), "expires_in_seconds": TICKET_LIFETIME.as_secs()}),
        )
    }
}

async fn upload(
    State(server): State<Server>,
    Extension(access): Extension<Access>,
    request: Request,
) -> Result<impl IntoResponse, Error> {
    let ticket = header_value(request.headers(), TICKET_HEADER).unwrap_or_default();
    let Grant::Upload {
        entry_id,
        name,
        size,
    } = server.redeem(access, ticket, Operation::Upload)?
    else {
        unreachable!()
    };
    let attachment = attachments::save_upload(
        &server.app.store,
        entry_id,
        name,
        request.into_body(),
        Some(size),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(attachment)))
}

async fn download(
    State(server): State<Server>,
    Extension(access): Extension<Access>,
    request: Request,
) -> Result<Response, Error> {
    if request.method() != Method::GET || request.headers().contains_key(header::RANGE) {
        return Err(Error::bad("transfer downloads require a GET without Range"));
    }
    let ticket = header_value(request.headers(), TICKET_HEADER).unwrap_or_default();
    let Grant::Download(id) = server.redeem(access, ticket, Operation::Download)? else {
        unreachable!()
    };
    attachments::serve_attachment(&server.app.store, id, request, false).await
}

async fn share_upload(
    State(server): State<Server>,
    Extension(access): Extension<Access>,
    Segment(id): Segment<String>,
    request: Request,
) -> Result<Json<share::Task>, Error> {
    let owner = access.share_owner()?;
    let (parts, body) = request.into_parts();
    Ok(Json(
        server
            .app
            .share
            .jobs
            .put_chunk(&id, owner, share::content_range(&parts.headers)?, body)
            .await?,
    ))
}
