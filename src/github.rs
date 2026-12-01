use std::{collections::HashSet, sync::Arc, time::Duration};

use futures_util::{StreamExt, stream};
use percent_encoding::percent_decode_str;
use reqwest::{Response, StatusCode, header};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sqlx::SqlitePool;
use tokio::{sync::Notify, task::JoinHandle, time::sleep};
use url::Url;

const TTL: i64 = 24 * 60 * 60;
const COOLDOWN: i64 = 5 * 60;
const MAX_RATE_LIMIT_WAIT: i64 = 24 * 60 * 60;
const PARALLEL: usize = 4;
const MAX_RESPONSE: usize = 512 * 1024;

#[derive(Deserialize, Serialize)]
pub(crate) struct Repo {
    owner: String,
    repo: String,
    stars: Option<i64>,
    last_commit_at: Option<String>,
    status: RepoStatus,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum RepoStatus {
    Pending,
    Ready,
    Stale,
    Unavailable,
}

pub(crate) fn repositories(urls: &[Url]) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    urls.iter()
        .filter_map(repo_from_url)
        .filter(|repo| seen.insert(repo.clone()))
        .collect()
}

fn repo_from_url(url: &Url) -> Option<(String, String)> {
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) || url.port().is_some() {
        return None;
    }
    let mut parts = url.path_segments()?;
    let owner = percent_decode_str(parts.next()?)
        .decode_utf8()
        .ok()?
        .to_ascii_lowercase();
    let repo = percent_decode_str(parts.next()?)
        .decode_utf8()
        .ok()?
        .to_ascii_lowercase();
    let repo = repo.strip_suffix(".git").unwrap_or(&repo);
    let owner_valid = !owner.is_empty()
        && owner.len() <= 39
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !owner.contains("--")
        && owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !matches!(
            owner.as_str(),
            "about"
                | "apps"
                | "collections"
                | "explore"
                | "features"
                | "login"
                | "marketplace"
                | "orgs"
                | "search"
                | "settings"
                | "sponsors"
                | "topics"
                | "users"
        );
    let repo_valid = !repo.is_empty()
        && repo.len() <= 100
        && !matches!(repo, "." | "..")
        && repo
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_'));
    (owner_valid && repo_valid).then(|| (owner, repo.to_owned()))
}

#[derive(Clone)]
pub(crate) struct Client {
    base: Url,
    http: reqwest::Client,
}

impl Client {
    pub(crate) fn public() -> anyhow::Result<Self> {
        Self::new(Url::parse("https://api.github.com/")?)
    }

    // The executable always uses the fixed public origin. Keeping the origin with the
    // transport also allows the actual HTTP client to be exercised with controlled responses.
    pub(crate) fn new(base: Url) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent("personal-database/0.1")
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { base, http })
    }

    async fn fetch(&self, owner: &str, repo: &str) -> Result<Metrics, Failure> {
        let repo_url = self.endpoint(&["repos", owner, repo]);
        let data: RepoResponse = self.json(&repo_url).await?;
        if data.private
            || data.stargazers_count < 0
            || data.default_branch.is_empty()
            || data.default_branch.len() > 1024
            || matches!(data.default_branch.as_str(), "." | "..")
        {
            return Err(Failure::Unavailable);
        }
        let head_url = self.endpoint(&["repos", owner, repo, "commits", &data.default_branch]);
        let head: HeadResponse = self.json(&head_url).await?;
        chrono::DateTime::parse_from_rfc3339(&head.commit.committer.date)
            .map_err(|_| Failure::Unavailable)?;
        Ok(Metrics {
            stars: data.stargazers_count,
            last_commit_at: head.commit.committer.date,
        })
    }

    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("GitHub API base URL has a path")
            .pop_if_empty()
            .extend(segments);
        url
    }

    async fn json<T: DeserializeOwned>(&self, url: &Url) -> Result<T, Failure> {
        for attempt in 0..2 {
            match self.request(url).await {
                Err(Failure::Transient) if attempt == 0 => sleep(Duration::from_millis(250)).await,
                result => return result,
            }
        }
        unreachable!()
    }

    async fn request<T: DeserializeOwned>(&self, url: &Url) -> Result<T, Failure> {
        let mut response = self
            .http
            .get(url.clone())
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| Failure::Transient)?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS
            || (status == StatusCode::FORBIDDEN
                && (response.headers().contains_key(header::RETRY_AFTER)
                    || response
                        .headers()
                        .get("x-ratelimit-remaining")
                        .is_some_and(|h| h == "0")))
        {
            return Err(Failure::RateLimited(rate_limit_delay(&response)));
        }
        if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT {
            return Err(Failure::Transient);
        }
        if !status.is_success() {
            return Err(Failure::Unavailable);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Transient)? {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                return Err(Failure::Unavailable);
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| Failure::Unavailable)
    }
}

fn rate_limit_delay(response: &Response) -> i64 {
    let headers = response.headers();
    let retry_after = headers
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok());
    let remaining = headers
        .get("x-ratelimit-remaining")
        .is_some_and(|h| h == "0");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64);
    let reset = headers
        .get("x-ratelimit-reset")
        .filter(|_| remaining)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .map(|v| v.saturating_sub(now));
    retry_after
        .into_iter()
        .chain(reset)
        .max()
        .unwrap_or(COOLDOWN)
        .clamp(COOLDOWN, MAX_RATE_LIMIT_WAIT)
}

#[derive(Deserialize)]
struct RepoResponse {
    stargazers_count: i64,
    default_branch: String,
    private: bool,
}

#[derive(Deserialize)]
struct HeadResponse {
    commit: Commit,
}
#[derive(Deserialize)]
struct Commit {
    committer: Committer,
}
#[derive(Deserialize)]
struct Committer {
    date: String,
}

struct Metrics {
    stars: i64,
    last_commit_at: String,
}
enum Failure {
    Unavailable,
    Transient,
    RateLimited(i64),
}

pub(crate) struct Worker {
    notify: Arc<Notify>,
    task: JoinHandle<()>,
}

impl Worker {
    pub(crate) fn start(db: SqlitePool, client: Client) -> Self {
        let notify = Arc::new(Notify::new());
        let task = tokio::spawn(run(db, client, notify.clone()));
        Self { notify, task }
    }

    pub(crate) fn wake(&self) {
        self.notify.notify_one();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn run(db: SqlitePool, client: Client, notify: Arc<Notify>) {
    loop {
        match refresh_batch(&db, &client).await {
            Ok(PARALLEL) => continue,
            Ok(_) => {}
            Err(error) => eprintln!("GitHub cache update failed: {error}"),
        }
        // Wake after writes, and revalidate expired entries even if no one is editing.
        tokio::select! {
            _ = notify.notified() => {},
            _ = sleep(Duration::from_secs(30)) => {},
        }
    }
}

async fn refresh_batch(db: &SqlitePool, client: &Client) -> Result<usize, sqlx::Error> {
    let due: Vec<(String, String)> = sqlx::query_as(
        "SELECT r.owner, r.repo FROM github_repos r
        WHERE r.next_attempt_at <= unixepoch()
          AND NOT EXISTS (SELECT 1 FROM github_rate_limit WHERE retry_at > unixepoch())
          AND EXISTS (SELECT 1 FROM entry_github g JOIN active_entries e ON e.id = g.entry_id
                      WHERE g.owner = r.owner AND g.repo = r.repo)
        ORDER BY r.next_attempt_at, r.owner, r.repo LIMIT ?",
    )
    .bind(PARALLEL as i64)
    .fetch_all(db)
    .await?;
    let count = due.len();
    let mut results = stream::iter(due.into_iter().map(|(owner, repo)| async move {
        let result = client.fetch(&owner, &repo).await;
        (owner, repo, result)
    }))
    .buffer_unordered(PARALLEL);
    while let Some((owner, repo, result)) = results.next().await {
        match result {
            Ok(metrics) => {
                sqlx::query("UPDATE github_repos SET stars = ?, last_commit_at = ?, fetched_at = unixepoch(),
                    failed = 0, next_attempt_at = unixepoch() + ? WHERE owner = ? AND repo = ?")
                    .bind(metrics.stars).bind(metrics.last_commit_at).bind(TTL).bind(owner).bind(repo).execute(db).await?;
            }
            Err(failure) => {
                let mut tx = db.begin().await?;
                let delay = if let Failure::RateLimited(delay) = failure {
                    sqlx::query(
                        "INSERT INTO github_rate_limit (id, retry_at) VALUES (1, unixepoch() + ?)
                        ON CONFLICT (id) DO UPDATE SET retry_at = max(retry_at, excluded.retry_at)",
                    )
                    .bind(delay)
                    .execute(&mut *tx)
                    .await?;
                    delay
                } else {
                    COOLDOWN
                };
                sqlx::query("UPDATE github_repos SET failed = 1, next_attempt_at = unixepoch() + ? WHERE owner = ? AND repo = ?")
                    .bind(delay).bind(owner).bind(repo).execute(&mut *tx).await?;
                tx.commit().await?;
            }
        }
    }
    Ok(count)
}
