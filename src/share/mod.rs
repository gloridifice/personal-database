//! Durable whole-library share jobs. SQLite owns stage transitions and upload offsets;
//! the worker's in-memory meter is only a view of its current attempt.
mod archive;
mod catalog;
mod web;

pub(crate) use web::{content_range, routes};

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sqlx::{
    SqliteConnection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use tokio::{
    fs,
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::Notify,
    task::JoinHandle,
    time::{sleep, timeout},
};
use uuid::Uuid;

use crate::{api::Error, attachments, github, store::Store};

pub(crate) const CHUNK_BYTES: usize = 8 * 1024 * 1024;
const TTL: i64 = 24 * 60 * 60;
const MAX_LIVE: i64 = 8;
const HISTORY: i64 = 7 * TTL;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub(crate) enum Owner {
    Web,
    McpWrite,
    McpDelete,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
enum Kind {
    Export,
    Import,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
enum Status {
    QueuedExport,
    Exporting,
    Uploading,
    QueuedValidation,
    Validating,
    AwaitingConfirmation,
    QueuedImport,
    Importing,
    Completed,
    Duplicate,
    Failed,
    Expired,
}

#[derive(sqlx::FromRow, Serialize)]
struct Job {
    id: String,
    source: Owner,
    kind: Kind,
    status: Status,
    name: String,
    size: Option<i64>,
    uploaded_bytes: i64,
    sha256: Option<String>,
    #[serde(skip)]
    preview: Option<String>,
    error: Option<String>,
    created_at: i64,
    updated_at: i64,
    expires_at: Option<i64>,
    #[serde(skip)]
    past: bool,
}

impl Job {
    fn visible(&self, owner: Owner) -> bool {
        owner == Owner::Web || (self.kind == Kind::Import && self.source == owner)
    }

    fn preview(&self) -> Result<Option<catalog::Preview>, Error> {
        self.preview
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(Error::internal)
    }

    fn in_status(&self, status: Status) -> Result<(), Error> {
        if self.past || self.status == Status::Expired {
            return Err(Error::new(StatusCode::GONE, "share task has expired"));
        }
        if self.status != status {
            return Err(conflict(
                "share task is not in the required stage; query its current status",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub(crate) struct Task {
    #[serde(flatten)]
    job: Job,
    preview: Option<catalog::Preview>,
    progress: Option<Progress>,
}

impl Task {
    pub(crate) fn upload_id(&self) -> Option<&str> {
        (self.job.status == Status::Uploading).then_some(&self.job.id)
    }
}

#[derive(Clone, Copy, Serialize)]
struct Progress {
    unit: &'static str,
    done: u64,
    total: Option<u64>,
}

#[derive(Clone, Default)]
struct Meter(Arc<Mutex<Option<Progress>>>);

impl Meter {
    fn value(&self) -> Option<Progress> {
        *self.0.lock().expect("share progress meter")
    }
    fn start(&self, unit: &'static str, total: Option<u64>) {
        *self.0.lock().expect("share progress meter") = Some(Progress {
            unit,
            done: 0,
            total,
        });
    }
    fn total(&self, total: u64) {
        if let Some(progress) = self.0.lock().expect("share progress meter").as_mut() {
            progress.total = Some(total);
        }
    }
    fn add(&self, amount: u64) {
        if let Some(progress) = self.0.lock().expect("share progress meter").as_mut() {
            progress.done += amount;
        }
    }
}

struct Running {
    id: String,
    status: Status,
    meter: Meter,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Upload {
    pub(crate) name: String,
    pub(crate) size: i64,
    pub(crate) sha256: String,
}

pub(crate) struct Worker {
    pub(crate) jobs: Arc<Jobs>,
    task: JoinHandle<()>,
}

impl Worker {
    pub(crate) async fn start(
        data: &Path,
        store: &Arc<Store>,
        github: &Arc<github::Worker>,
    ) -> anyhow::Result<Self> {
        let root = data.join("share");
        fs::create_dir_all(&root).await?;
        let read = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(data.join("library.sqlite3"))
                    .read_only(true)
                    .busy_timeout(Duration::from_secs(5)),
            )
            .await?;
        let jobs = Arc::new(Jobs {
            store: Arc::downgrade(store),
            db: store.db.clone(),
            read,
            root,
            github: Arc::downgrade(github),
            wake: Notify::new(),
            transfers: Arc::new(tokio::sync::Mutex::new(())),
            running: Mutex::default(),
        });
        let task = tokio::spawn(jobs.clone().run());
        Ok(Self { jobs, task })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(crate) struct Jobs {
    store: Weak<Store>,
    db: SqlitePool,
    read: SqlitePool,
    root: PathBuf,
    github: Weak<github::Worker>,
    wake: Notify,
    transfers: Arc<tokio::sync::Mutex<()>>,
    running: Mutex<Option<Running>>,
}

impl Jobs {
    fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    async fn lookup(&self, id: &str, owner: Owner) -> Result<Job, Error> {
        let id = Uuid::parse_str(id)
            .map_err(|_| Error::missing("share task"))?
            .to_string();
        sqlx::query_as::<_, Job>("SELECT * FROM share_job_view WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.read)
            .await?
            .filter(|job| job.visible(owner))
            .ok_or_else(|| Error::missing("share task"))
    }

    fn view(&self, mut job: Job) -> Result<Task, Error> {
        if job.past {
            job.status = Status::Expired;
            job.preview = None;
        }
        let preview = job.preview()?;
        let progress = if job.status == Status::Uploading {
            Some(Progress {
                unit: "bytes",
                done: job.uploaded_bytes as u64,
                total: job.size.map(|n| n as u64),
            })
        } else {
            self.running
                .lock()
                .expect("running share job")
                .as_ref()
                .filter(|r| r.id == job.id && r.status == job.status)
                .and_then(|r| r.meter.value())
        };
        Ok(Task {
            job,
            preview,
            progress,
        })
    }

    pub(crate) async fn get(&self, id: &str, owner: Owner) -> Result<Task, Error> {
        self.view(self.lookup(id, owner).await?)
    }

    async fn list(&self) -> Result<Vec<Task>, Error> {
        let rows = sqlx::query_as::<_, Job>("SELECT * FROM share_job_view ORDER BY
            CASE WHEN status IN ('completed','duplicate','failed','expired') OR past THEN 1 ELSE 0 END,
            sequence DESC LIMIT 50").fetch_all(&self.read).await?;
        rows.into_iter().map(|job| self.view(job)).collect()
    }

    async fn start_export(&self) -> Result<Task, Error> {
        let id = Uuid::new_v4().to_string();
        let mut tx = self.db.begin().await?;
        capacity(&mut tx).await?;
        sqlx::query("INSERT INTO share_jobs (id, source, kind, status, name) VALUES (?, 'web', 'export', 'queued_export', ?)")
            .bind(&id).bind(format!("personal-database-{id}.zip")).execute(&mut *tx).await?;
        tx.commit().await?;
        self.wake.notify_one();
        self.get(&id, Owner::Web).await
    }

    pub(crate) async fn start_import(&self, owner: Owner, input: Upload) -> Result<Task, Error> {
        attachments::check_name(&input.name)?;
        if input.name.len() > 1024 || input.size <= 0 {
            return Err(Error::bad(
                "share ZIP needs a name up to 1024 bytes and a positive size",
            ));
        }
        if input.size as u64 > archive::MAX_BYTES {
            return Err(Error::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "share ZIP exceeds 64 GiB",
            ));
        }
        if input.sha256.len() != 64 || !input.sha256.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::bad("sha256 must be a 64-digit hex string"));
        }
        let sha256 = input.sha256.to_ascii_lowercase();
        let mut tx = self.db.begin().await?;
        let existing: Option<String> = sqlx::query_scalar("SELECT id FROM share_jobs
            WHERE source = ? AND status = 'uploading' AND size = ? AND sha256 = ? AND expires_at > unixepoch()
            ORDER BY rowid DESC LIMIT 1")
            .bind(owner).bind(input.size).bind(&sha256).fetch_optional(&mut *tx).await?;
        let id = if let Some(id) = existing {
            id
        } else {
            capacity(&mut tx).await?;
            let id = Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO share_jobs (id, source, kind, status, name, size, sha256, expires_at)
                VALUES (?, ?, 'import', 'uploading', ?, ?, ?, unixepoch() + ?)",
            )
            .bind(&id)
            .bind(owner)
            .bind(input.name)
            .bind(input.size)
            .bind(sha256)
            .bind(TTL)
            .execute(&mut *tx)
            .await?;
            id
        };
        tx.commit().await?;
        self.get(&id, owner).await
    }

    pub(crate) async fn put_chunk(
        self: &Arc<Self>,
        id: &str,
        owner: Owner,
        range: &str,
        body: Body,
    ) -> Result<Task, Error> {
        let range = Chunk::parse(range)?;
        let length = (range.end - range.start + 1) as usize;
        // Bound memory use for simultaneous clients; also serialize with expiry and
        // ensure that two requests at the same offset can't both append.
        let transfer = self.transfers.clone().lock_owned().await;
        let job = self.lookup(id, owner).await?;
        job.in_status(Status::Uploading)?;
        if range.size != job.size.unwrap_or_default() || range.start != job.uploaded_bytes {
            return Err(conflict(
                "upload size or offset changed; query uploaded_bytes before retrying",
            ));
        }
        let data = timeout(Duration::from_secs(30), to_bytes(body, length))
            .await
            .map_err(|_| Error::new(StatusCode::REQUEST_TIMEOUT, "upload chunk timed out"))?
            .map_err(|_| Error::bad("upload chunk is incomplete or larger than Content-Range"))?;
        if data.len() != length {
            return Err(Error::bad("upload chunk does not match Content-Range"));
        }
        // Once a complete chunk is present, hold the lock through durable
        // acknowledgement even if the request future is cancelled mid-write.
        let jobs = self.clone();
        let store = self
            .store
            .upgrade()
            .ok_or_else(|| Error::internal("share worker shutting down"))?;
        tokio::spawn(async move {
            let (_transfer, _guard) = (transfer, store);
            jobs.append_chunk(&job.id, range, data).await?;
            jobs.get(&job.id, owner).await
        })
        .await
        .map_err(Error::internal)?
    }

    async fn append_chunk(
        &self,
        id: &str,
        Chunk { start, end, size }: Chunk,
        data: axum::body::Bytes,
    ) -> Result<(), Error> {
        let dir = self.dir(id);
        fs::create_dir_all(&dir).await.map_err(disk_error)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(start == 0)
            .truncate(false)
            .open(dir.join("input.zip"))
            .await
            .map_err(disk_error)?;
        if file.metadata().await?.len() < start as u64 {
            return Err(Error::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "upload bytes are missing on disk",
            ));
        }
        file.set_len(start as u64).await.map_err(disk_error)?;
        file.seek(io::SeekFrom::Start(start as u64)).await?;
        file.write_all(&data).await.map_err(disk_error)?;
        file.flush().await.map_err(disk_error)?;
        file.sync_all().await.map_err(disk_error)?;
        drop(file);
        if start == 0 {
            let root = self.root.clone();
            tokio::task::spawn_blocking(move || {
                sync_dir(&dir)?;
                sync_dir(&root)
            })
            .await
            .map_err(Error::internal)??;
        }
        let next = end + 1;
        sqlx::query(
            "UPDATE share_jobs SET uploaded_bytes = ?, updated_at = unixepoch(),
            status = CASE WHEN ? THEN 'queued_validation' ELSE 'uploading' END,
            expires_at = CASE WHEN ? THEN NULL ELSE unixepoch() + ? END WHERE id = ?",
        )
        .bind(next)
        .bind(next == size)
        .bind(next == size)
        .bind(TTL)
        .bind(id)
        .execute(&self.db)
        .await?;
        if next == size {
            self.wake.notify_one();
        }
        Ok(())
    }

    pub(crate) async fn confirm(
        &self,
        id: &str,
        owner: Owner,
        preview_id: &str,
    ) -> Result<Task, Error> {
        let job = self.lookup(id, owner).await?;
        job.in_status(Status::AwaitingConfirmation)?;
        if !job.preview()?.is_some_and(|p| p.id == preview_id) {
            return Err(conflict(
                "import preview changed; review it before confirming again",
            ));
        }
        let changed = sqlx::query("UPDATE share_jobs SET status = 'queued_import', updated_at = unixepoch(), expires_at = NULL, error = NULL
            WHERE id = ? AND status = 'awaiting_confirmation' AND expires_at > unixepoch() AND preview = ?")
            .bind(&job.id).bind(&job.preview).execute(&self.db).await?.rows_affected();
        if changed != 1 {
            return Err(conflict("import preview changed; query the current task"));
        }
        self.wake.notify_one();
        self.get(&job.id, owner).await
    }

    async fn run(self: Arc<Self>) {
        loop {
            if let Err(error) = self.clean().await {
                eprintln!("share cleanup failed: {}", error.message);
            }
            match self.next().await {
                Ok(Some(job)) => {
                    let Some(store) = self.store.upgrade() else {
                        return;
                    };
                    if let Err(error) = self.execute(job, &store).await {
                        eprintln!("share worker cannot record task outcome: {}", error.message);
                    } else {
                        continue;
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("share worker failed to read queue: {error}"),
            }
            tokio::select! { _ = self.wake.notified() => {}, _ = sleep(Duration::from_secs(30)) => {} }
        }
    }

    async fn next(&self) -> Result<Option<Job>, sqlx::Error> {
        sqlx::query_as::<_, Job>("SELECT * FROM share_job_view WHERE status IN ('queued_export','exporting',
            'queued_validation','validating','queued_import','importing') ORDER BY sequence LIMIT 1")
        .fetch_optional(&self.read)
        .await
    }

    async fn execute(&self, job: Job, store: &Arc<Store>) -> Result<(), Error> {
        let status = match job.status {
            Status::QueuedExport | Status::Exporting => Status::Exporting,
            Status::QueuedValidation | Status::Validating => Status::Validating,
            Status::QueuedImport | Status::Importing => Status::Importing,
            _ => return Err(Error::internal("share worker picked an inactive stage")),
        };
        sqlx::query("UPDATE share_jobs SET status = ?, updated_at = unixepoch() WHERE id = ?")
            .bind(status)
            .bind(&job.id)
            .execute(&self.db)
            .await?;
        let meter = Meter::default();
        *self.running.lock().expect("running share job") = Some(Running {
            id: job.id.clone(),
            status,
            meter: meter.clone(),
        });
        let result = match status {
            Status::Exporting => self.export(&job, store, meter).await,
            Status::Validating => self.validate(&job, store, meter).await,
            Status::Importing => self.import(&job, store, meter).await,
            _ => unreachable!(),
        };
        *self.running.lock().expect("running share job") = None;
        if let Err(error) = result {
            let mut tx = self.db.begin().await?;
            sqlx::query("UPDATE share_jobs SET status = 'failed', expires_at = NULL, updated_at = unixepoch(), error = ? WHERE id = ? AND status = ?")
                .bind(&error.message).bind(&job.id).bind(status).execute(&mut *tx).await?;
            let keys = catalog::release_snapshot(&mut tx, &job.id).await?;
            tx.commit().await?;
            attachments::remove_unreferenced(&self.db, &store.files, keys).await;
        }
        Ok(())
    }

    async fn export(&self, job: &Job, store: &Arc<Store>, meter: Meter) -> Result<(), Error> {
        let dir = self.dir(&job.id);
        let output = dir.join("output.zip");
        let size = match fs::metadata(output).await {
            Ok(info) => info.len(), // Published ZIP survived an interruption before the status transaction.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let (json, pins) = catalog::snapshot(&self.db, &job.id).await?;
                let root = self.root.clone();
                let files = store.files.clone();
                blocking(store, move || {
                    std::fs::create_dir_all(&dir).map_err(disk_error)?;
                    sync_dir(&root)?;
                    archive::pack(&dir, &files, &json, &pins, &meter)
                })
                .await?
            }
            Err(e) => return Err(disk_error(e)),
        };
        let mut tx = self.db.begin().await?;
        sqlx::query("UPDATE share_jobs SET status = 'completed', size = ?, expires_at = unixepoch() + ?, updated_at = unixepoch() WHERE id = ?")
            .bind(size as i64).bind(TTL).bind(&job.id).execute(&mut *tx).await?;
        let keys = catalog::release_snapshot(&mut tx, &job.id).await?;
        tx.commit().await?;
        attachments::remove_unreferenced(&self.db, &store.files, keys).await;
        Ok(())
    }

    async fn validate(&self, job: &Job, store: &Arc<Store>, meter: Meter) -> Result<(), Error> {
        let dir = self.dir(&job.id);
        let input = dir.join("input.zip");
        let size = job
            .size
            .ok_or_else(|| Error::internal("import without size"))? as u64;
        let digest = blocking(store, {
            let input = input.clone();
            let meter = meter.clone();
            move || archive::hash_file(&input, size, &meter)
        })
        .await?;
        if Some(digest.as_str()) != job.sha256.as_deref() {
            return Err(Error::bad(
                "uploaded ZIP SHA-256 does not match the selected file",
            ));
        }
        if imported(&mut *self.read.acquire().await?, &digest).await? {
            return duplicate(&mut *self.db.acquire().await?, &job.id).await;
        }
        let checked = blocking(store, move || {
            archive::unpack(&input, &dir.join("checked"), size, &meter)
        })
        .await?;
        let mut tx = self.db.begin().await?;
        let plan = catalog::plan(&mut tx, &checked.manifest).await?;
        preview(&mut tx, &job.id, plan.preview, None).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn import(&self, job: &Job, store: &Arc<Store>, meter: Meter) -> Result<(), Error> {
        let digest = job
            .sha256
            .as_deref()
            .ok_or_else(|| Error::internal("import without SHA-256"))?;
        if imported(&mut *self.read.acquire().await?, digest).await? {
            return duplicate(&mut *self.db.acquire().await?, &job.id).await;
        }
        let confirmed = job
            .preview()?
            .ok_or_else(|| Error::internal("import without confirmed preview"))?;
        meter.start("items", Some(confirmed.steps()));
        let source = self.dir(&job.id).join("checked");
        let dest = store.files.clone();
        let (installed, checked) = blocking(store, {
            let meter = meter.clone();
            move || {
                let checked = archive::load_checked(&source)?;
                let mut installed = HashMap::new();
                let staged = catalog::install_files(
                    &checked.manifest,
                    &source,
                    &dest,
                    &mut installed,
                    &meter,
                );
                Ok((installed, staged.map(|()| checked)))
            }
        })
        .await?;
        let result = async {
            let checked = checked?;
            let mut tx = self.db.begin().await?;
            let mut committed = false;
            if imported(&mut tx, digest).await? {
                duplicate(&mut tx, &job.id).await?;
            } else {
                let plan = catalog::plan(&mut tx, &checked.manifest).await?;
                if plan.preview.id != confirmed.id {
                    preview(&mut tx, &job.id, plan.preview, Some("library changed; review the new import preview")).await?;
                } else {
                    catalog::insert(&mut tx, checked, &plan, &installed, &meter).await?;
                    sqlx::query("INSERT INTO share_imports (sha256) VALUES (?)").bind(digest).execute(&mut *tx).await?;
                    sqlx::query("UPDATE share_jobs SET status = 'completed', updated_at = unixepoch(), preview = NULL, error = NULL WHERE id = ?")
                        .bind(&job.id).execute(&mut *tx).await?;
                    committed = true;
                }
            }
            tx.commit().await?;
            Ok(committed)
        }.await;
        match result {
            Ok(true) => {
                if let Some(github) = self.github.upgrade() {
                    github.wake();
                }
            }
            _ => {
                attachments::remove_unreferenced(
                    &self.db,
                    &store.files,
                    installed.into_values().collect(),
                )
                .await
            }
        }
        result.map(|_| ())
    }

    async fn clean(&self) -> Result<(), Error> {
        // Expiration may not race a chunk being written and acknowledged.
        {
            let _transfer = self.transfers.lock().await;
            sqlx::query("UPDATE share_jobs SET status = 'expired', preview = NULL, expires_at = NULL, updated_at = unixepoch()
                         WHERE expires_at <= unixepoch()").execute(&self.db).await?;
        }
        let terminal: Vec<String> = sqlx::query_scalar("SELECT id FROM share_jobs WHERE cleaned = 0 AND
            (status IN ('failed','duplicate','expired') OR (status = 'completed' AND kind = 'import'))")
            .fetch_all(&self.read).await?;
        for id in terminal {
            if let Err(e) = fs::remove_dir_all(self.dir(&id)).await
                && e.kind() != io::ErrorKind::NotFound
            {
                eprintln!("could not clean up expired sharing files for {id}: {e}");
                continue;
            }
            sqlx::query("UPDATE share_jobs SET cleaned = 1 WHERE id = ?")
                .bind(id)
                .execute(&self.db)
                .await?;
        }
        sqlx::query("DELETE FROM share_jobs WHERE cleaned = 1 AND updated_at < unixepoch() - ?")
            .bind(HISTORY)
            .execute(&self.db)
            .await?;
        Ok(())
    }
}

async fn capacity(conn: &mut SqliteConnection) -> Result<(), Error> {
    let live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM share_jobs WHERE
        status NOT IN ('duplicate','failed','expired') AND (expires_at IS NULL OR expires_at > unixepoch())
        AND (status != 'completed' OR kind = 'export')").fetch_one(conn).await?;
    if live >= MAX_LIVE {
        return Err(Error::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too many unfinished or retained share tasks",
        ));
    }
    Ok(())
}

async fn imported(conn: &mut SqliteConnection, sha: &str) -> Result<bool, Error> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM share_imports WHERE sha256 = ?)")
            .bind(sha)
            .fetch_one(conn)
            .await?,
    )
}

async fn duplicate(conn: &mut SqliteConnection, id: &str) -> Result<(), Error> {
    sqlx::query("UPDATE share_jobs SET status = 'duplicate', preview = NULL, error = NULL, updated_at = unixepoch() WHERE id = ?")
        .bind(id).execute(conn).await?;
    Ok(())
}

async fn preview(
    conn: &mut SqliteConnection,
    id: &str,
    plan: catalog::Preview,
    note: Option<&str>,
) -> Result<(), Error> {
    let json = serde_json::to_string(&plan).map_err(Error::internal)?;
    sqlx::query("UPDATE share_jobs SET status = 'awaiting_confirmation', updated_at = unixepoch(), expires_at = unixepoch() + ?, preview = ?, error = ? WHERE id = ?")
        .bind(TTL).bind(json).bind(note).bind(id).execute(conn).await?;
    Ok(())
}

async fn blocking<T: Send + 'static>(
    store: &Arc<Store>,
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    // Keep the data-directory lock while any non-cancellable filesystem work runs.
    let guard = store.clone();
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        work()
    })
    .await
    .map_err(Error::internal)?
}

fn conflict(message: &str) -> Error {
    Error::new(StatusCode::CONFLICT, message)
}

fn disk_error(error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::StorageFull {
        Error::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "not enough disk space for the share ZIP and its temporary files",
        )
    } else {
        error.into()
    }
}

fn sync_dir(dir: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    std::fs::File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(disk_error)?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

struct Chunk {
    start: i64,
    end: i64,
    size: i64,
}

impl Chunk {
    fn parse(value: &str) -> Result<Self, Error> {
        let invalid = || Error::bad("expected Content-Range: bytes start-end/total");
        let (range, size) = value
            .strip_prefix("bytes ")
            .and_then(|s| s.split_once('/'))
            .ok_or_else(invalid)?;
        let (start, end) = range.split_once('-').ok_or_else(invalid)?;
        let number = |s: &str| {
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse::<i64>().ok())
                .flatten()
                .ok_or_else(invalid)
        };
        let (start, end, size) = (number(start)?, number(end)?, number(size)?);
        if start > end || end >= size {
            return Err(invalid());
        }
        if end - start + 1 > CHUNK_BYTES as i64 {
            return Err(Error::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "share chunk exceeds 8 MiB",
            ));
        }
        Ok(Self { start, end, size })
    }
}
