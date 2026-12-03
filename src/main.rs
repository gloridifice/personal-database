mod api;
mod attachments;
mod github;
mod library;
mod mcp;
mod share;
mod store;
mod trash;

use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::Context;
use axum::Router;
use futures_util::FutureExt;
use tower_http::services::ServeDir;

#[derive(Clone)]
struct App {
    github: Arc<github::Worker>,
    store: Arc<store::Store>,
    share: Arc<share::Worker>,
}

impl App {
    async fn open(data_dir: PathBuf, client: github::Client) -> anyhow::Result<Self> {
        let store = Arc::new(store::Store::open(data_dir.clone()).await?);
        let github = Arc::new(github::Worker::start(store.db.clone(), client));
        let share = Arc::new(share::Worker::start(&data_dir, &store, &github).await?);
        Ok(Self {
            store,
            github,
            share,
        })
    }

    fn router(self, frontend_dist: PathBuf) -> Router {
        Router::new()
            .nest(
                "/api",
                api::routes()
                    .merge(attachments::routes())
                    .merge(trash::routes())
                    .merge(share::routes())
                    .fallback(api::not_found)
                    .method_not_allowed_fallback(api::method_not_allowed),
            )
            .fallback_service(ServeDir::new(frontend_dist))
            .with_state(self)
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let data_dir = env::var_os("PERSONAL_DATABASE_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data"));
    let addr: SocketAddr = env::var("PERSONAL_DATABASE_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:4318".to_owned())
        .parse()
        .context("invalid PERSONAL_DATABASE_ADDR")?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .context("bind HTTP address")?;
    let mcp = if let Some(config) = mcp::Config::from_env()? {
        let listener = tokio::net::TcpListener::bind(config.addr)
            .await
            .context("bind MCP address")?;
        Some((config, listener))
    } else {
        None
    };
    let app = App::open(data_dir, github::Client::public()?).await?;
    let shutdown = async {
        let _ = tokio::signal::ctrl_c().await;
    }
    .shared();
    let mcp_server = async {
        if let Some((config, listener)) = mcp {
            let addr = listener.local_addr()?;
            println!("Personal database MCP: http://{addr}/mcp");
            let router = config.router(app.clone(), addr);
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown.clone())
                .await?;
        }
        Ok::<_, std::io::Error>(())
    };
    println!("Personal database: http://{}", listener.local_addr()?);
    let web = axum::serve(listener, app.clone().router(PathBuf::from("frontend/dist")))
        .with_graceful_shutdown(shutdown.clone());
    tokio::try_join!(mcp_server, web.into_future())?;
    Ok(())
}

#[cfg(test)]
mod tests;
