use std::{fs::File, path::PathBuf, time::Duration};

use anyhow::Context;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::{
    Connection, FromRow, SqliteConnection, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use url::Url;

use crate::{api::Error, github};

pub(crate) struct Store {
    pub(crate) db: SqlitePool,
    pub(crate) files: PathBuf,
    _lock: File,
}

impl Store {
    pub(crate) async fn open(data_dir: PathBuf) -> anyhow::Result<Self> {
        tokio::fs::create_dir_all(&data_dir).await?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data_dir.join("library.lock"))?;
        lock.try_lock()
            .context("data directory is already in use or does not support file locking")?;
        let files = data_dir.join("attachments");
        tokio::fs::create_dir_all(&files).await?;
        // Serialize transactions, including reads that open a file before allowing deletion.
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(data_dir.join("library.sqlite3"))
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .journal_mode(SqliteJournalMode::Wal)
                    .synchronous(SqliteSynchronous::Full)
                    .busy_timeout(Duration::from_secs(5)),
            )
            .await?;
        let mut tx = db.begin().await?;
        let version = sqlx::query_scalar::<_, i64>("PRAGMA user_version")
            .fetch_one(&mut *tx)
            .await?;
        if !(0..=4).contains(&version) {
            anyhow::bail!("unsupported SQLite schema version {version}");
        }
        if version == 0 {
            sqlx::raw_sql(include_str!("schema.sql"))
                .execute(&mut *tx)
                .await?;
        }
        if version < 2 {
            sqlx::raw_sql(include_str!("schema-v2.sql"))
                .execute(&mut *tx)
                .await?;
        }
        if version < 3 {
            sqlx::raw_sql(include_str!("schema-v3.sql"))
                .execute(&mut *tx)
                .await?;
        }
        if version < 4 {
            sqlx::raw_sql(include_str!("schema-v4.sql"))
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        let store = Self {
            db,
            files,
            _lock: lock,
        };
        crate::attachments::clean_orphans(&store).await?;
        Ok(store)
    }
}

#[derive(Deserialize)]
pub(crate) struct NameInput {
    pub(crate) name: String,
}

#[derive(Deserialize, FromRow, Serialize)]
pub(crate) struct Named {
    pub(crate) id: i64,
    pub(crate) name: String,
}

#[derive(Serialize)]
pub(crate) struct CollectionNav {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) lists: Vec<Named>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub(crate) struct Alias {
    pub(crate) locale: String,
    pub(crate) value: String,
}

#[derive(Deserialize)]
pub(crate) struct TagInput {
    pub(crate) name: String,
    pub(crate) aliases: Vec<Alias>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Tag {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) aliases: Vec<Alias>,
}

#[derive(Deserialize, FromRow, Serialize)]
pub(crate) struct Author {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuthorUpdate {
    pub(crate) name: String,
    pub(crate) url: String,
}

#[derive(Clone, Copy, Default, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CardType {
    #[default]
    Regular,
    Illustration,
}

impl CardType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Illustration => "illustration",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct EntryInput {
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) subtitle: String,
    pub(crate) description: String,
    pub(crate) card_type: CardType,
    pub(crate) links: Vec<String>,
    pub(crate) author_ids: Vec<String>,
    pub(crate) list_ids: Vec<i64>,
    pub(crate) tag_ids: Vec<i64>,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct NewEntry {
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) subtitle: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) card_type: CardType,
    #[serde(default)]
    pub(crate) links: Vec<String>,
    #[serde(default)]
    pub(crate) author_ids: Vec<String>,
    #[serde(default)]
    pub(crate) list_ids: Vec<i64>,
    #[serde(default)]
    pub(crate) tag_ids: Vec<i64>,
}

impl From<NewEntry> for EntryInput {
    fn from(new: NewEntry) -> Self {
        Self {
            title: new.title,
            subtitle: new.subtitle,
            description: new.description,
            card_type: new.card_type,
            links: new.links,
            author_ids: new.author_ids,
            list_ids: new.list_ids,
            tag_ids: new.tag_ids,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Entry {
    pub(crate) id: i64,
    pub(crate) collection_id: i64,
    #[serde(flatten)]
    pub(crate) content: EntryInput,
    pub(crate) attachments: Vec<Attachment>,
    pub(crate) cover_attachment_id: Option<i64>,
    pub(crate) github: Vec<github::Repo>,
}

#[derive(FromRow, Deserialize, Serialize)]
pub(crate) struct Attachment {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) size: i64,
    pub(crate) preview_kind: Option<String>,
}

pub(crate) fn required(value: &str, field: &str) -> Result<String, Error> {
    let value = value.trim();
    if value.is_empty() || value.contains('\0') {
        return Err(Error::bad(format!(
            "{field} must not be empty or contain NUL"
        )));
    }
    Ok(value.to_owned())
}

pub(crate) fn web_url(value: &str) -> Result<Url, Error> {
    Url::parse(value)
        .ok()
        .filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        })
        .ok_or_else(|| Error::bad("links must be absolute HTTP(S) URLs without credentials"))
}

pub(crate) fn author_id(id: &str) -> Result<(), Error> {
    if id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !id.ends_with('_')
        && !id.contains("__")
    {
        Ok(())
    } else {
        Err(Error::bad("author ID must be lowercase ASCII snake_case"))
    }
}

pub(crate) fn author_url(url: &str) -> Result<String, Error> {
    let url = url.trim();
    if !url.is_empty() {
        web_url(url)?;
    }
    Ok(url.to_owned())
}

pub(crate) async fn require_collection(conn: &mut SqliteConnection, id: i64) -> Result<(), Error> {
    sqlx::query_scalar::<_, i64>("SELECT id FROM active_collections WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("collection"))?;
    Ok(())
}

pub(crate) async fn require_entry(conn: &mut SqliteConnection, id: i64) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT collection_id FROM active_entries WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("entry"))
}

pub(crate) async fn navigation(db: &SqlitePool) -> Result<Vec<CollectionNav>, Error> {
    let rows = sqlx::query_as::<_, (i64, String, String)>(
        "SELECT c.id, c.name, (SELECT json_group_array(json_object('id', id, 'name', name) ORDER BY id)
         FROM active_lists WHERE collection_id = c.id) FROM active_collections c ORDER BY c.id"
    ).fetch_all(db).await?;
    rows.into_iter()
        .map(|(id, name, lists)| {
            Ok(CollectionNav {
                id,
                name,
                lists: json(&lists)?,
            })
        })
        .collect()
}

pub(crate) async fn tags(conn: &mut SqliteConnection, collection: i64) -> Result<Vec<Tag>, Error> {
    require_collection(conn, collection).await?;
    let rows = sqlx::query_as::<_, (i64, String, String)>(
        "SELECT t.id, t.name, (SELECT json_group_array(json_object('locale', locale, 'value', value) ORDER BY position)
         FROM tag_aliases WHERE tag_id = t.id) FROM tags t WHERE t.collection_id = ? ORDER BY t.id"
    ).bind(collection).fetch_all(conn).await?;
    rows.into_iter()
        .map(|(id, name, aliases)| {
            Ok(Tag {
                id,
                name,
                aliases: json(&aliases)?,
            })
        })
        .collect()
}

pub(crate) enum WriteTarget {
    NewIn(i64),
    Existing(i64),
}

pub(crate) async fn save_tag(
    conn: &mut SqliteConnection,
    target: WriteTarget,
    input: TagInput,
) -> Result<Tag, Error> {
    let name = required(&input.name, "name")?;
    let aliases = input
        .aliases
        .into_iter()
        .map(|alias| {
            Ok(Alias {
                locale: required(&alias.locale, "alias locale")?,
                value: required(&alias.value, "alias value")?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let id = match target {
        WriteTarget::Existing(id) => {
            sqlx::query_scalar::<_, i64>("UPDATE tags SET name = ? WHERE id = ? RETURNING id")
                .bind(&name)
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?
                .ok_or_else(|| Error::missing("tag"))?;
            sqlx::query("DELETE FROM tag_aliases WHERE tag_id = ?")
                .bind(id)
                .execute(&mut *conn)
                .await?;
            id
        }
        WriteTarget::NewIn(collection) => {
            require_collection(conn, collection).await?;
            sqlx::query_scalar("INSERT INTO tags (collection_id, name) VALUES (?, ?) RETURNING id")
                .bind(collection)
                .bind(&name)
                .fetch_one(&mut *conn)
                .await?
        }
    };
    for (position, alias) in aliases.iter().enumerate() {
        sqlx::query(
            "INSERT INTO tag_aliases (tag_id, position, locale, value) VALUES (?, ?, ?, ?)",
        )
        .bind(id)
        .bind(position as i64)
        .bind(&alias.locale)
        .bind(&alias.value)
        .execute(&mut *conn)
        .await?;
    }
    Ok(Tag { id, name, aliases })
}

pub(crate) async fn save_entry(
    conn: &mut SqliteConnection,
    target: WriteTarget,
    mut input: EntryInput,
) -> Result<Entry, Error> {
    use std::collections::HashSet;

    input.title = required(&input.title, "title")?;
    if input.subtitle.contains('\0') {
        return Err(Error::bad("subtitle must not contain NUL"));
    }
    input.subtitle = input.subtitle.trim().to_owned();
    let urls = input
        .links
        .iter_mut()
        .map(|link| {
            *link = link.trim().to_owned();
            web_url(link)
        })
        .collect::<Result<Vec<_>, _>>()?;
    for author in &input.author_ids {
        author_id(author)?;
    }
    let repos = github::repositories(&urls);

    let (id, collection) = match target {
        WriteTarget::Existing(id) => {
            let collection = require_entry(conn, id).await?;
            sqlx::query(
                "UPDATE entries SET title = ?, subtitle = ?, description = ?, card_type = ? WHERE id = ?",
            )
            .bind(&input.title)
            .bind(&input.subtitle)
            .bind(&input.description)
            .bind(input.card_type.as_str())
            .bind(id)
            .execute(&mut *conn)
            .await?;
            for delete in [
                "DELETE FROM entry_links WHERE entry_id = ?",
                "DELETE FROM entry_authors WHERE entry_id = ?",
                // The public input replaces visible memberships only. Keep links to recycled lists.
                "DELETE FROM entry_lists WHERE entry_id = ? AND list_id IN (SELECT id FROM active_lists)",
                "DELETE FROM entry_tags WHERE entry_id = ?",
                "DELETE FROM entry_github WHERE entry_id = ?",
            ] {
                sqlx::query(delete).bind(id).execute(&mut *conn).await?;
            }
            (id, collection)
        }
        WriteTarget::NewIn(collection) => {
            require_collection(conn, collection).await?;
            let id = sqlx::query_scalar(
                "INSERT INTO entries (collection_id, title, subtitle, description, card_type) VALUES (?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(collection)
            .bind(&input.title)
            .bind(&input.subtitle)
            .bind(&input.description)
            .bind(input.card_type.as_str())
            .fetch_one(&mut *conn)
            .await?;
            (id, collection)
        }
    };
    for (position, url) in input.links.iter().enumerate() {
        sqlx::query("INSERT INTO entry_links (entry_id, position, url) VALUES (?, ?, ?)")
            .bind(id)
            .bind(position as i64)
            .bind(url)
            .execute(&mut *conn)
            .await?;
    }
    let mut included = HashSet::new();
    for (position, author) in input
        .author_ids
        .iter()
        .enumerate()
        .filter(|(_, a)| included.insert(*a))
    {
        sqlx::query("INSERT INTO entry_authors (entry_id, position, author_id) VALUES (?, ?, ?)")
            .bind(id)
            .bind(position as i64)
            .bind(author)
            .execute(&mut *conn)
            .await
            .map_err(|e| relation_error(e, "unknown author reference"))?;
    }
    let mut included = HashSet::new();
    for list in input.list_ids.into_iter().filter(|id| included.insert(*id)) {
        let result = sqlx::query(
            "INSERT INTO entry_lists (collection_id, entry_id, list_id)
            SELECT collection_id, ?, id FROM active_lists WHERE id = ? AND collection_id = ?",
        )
        .bind(id)
        .bind(list)
        .bind(collection)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() == 0 {
            return Err(Error::bad(
                "list reference must be an active list in the entry's collection",
            ));
        }
    }
    included.clear();
    for tag in input.tag_ids.into_iter().filter(|id| included.insert(*id)) {
        sqlx::query("INSERT INTO entry_tags (collection_id, entry_id, tag_id) VALUES (?, ?, ?)")
            .bind(collection)
            .bind(id)
            .bind(tag)
            .execute(&mut *conn)
            .await
            .map_err(|e| {
                relation_error(e, "tag reference must belong to the entry's collection")
            })?;
    }
    for (position, (owner, repo)) in repos.iter().enumerate() {
        sqlx::query("INSERT INTO github_repos (owner, repo) VALUES (?, ?) ON CONFLICT DO NOTHING")
            .bind(owner)
            .bind(repo)
            .execute(&mut *conn)
            .await?;
        sqlx::query(
            "INSERT INTO entry_github (entry_id, position, owner, repo) VALUES (?, ?, ?, ?)",
        )
        .bind(id)
        .bind(position as i64)
        .bind(owner)
        .bind(repo)
        .execute(&mut *conn)
        .await?;
    }
    entry(conn, id).await
}

fn relation_error(error: sqlx::Error, message: &str) -> Error {
    if error
        .as_database_error()
        .is_some_and(|error| error.is_foreign_key_violation())
    {
        Error::bad(message)
    } else {
        error.into()
    }
}

#[derive(FromRow)]
struct EntryRow {
    id: i64,
    collection_id: i64,
    title: String,
    subtitle: String,
    description: String,
    card_type: String,
    links: String,
    author_ids: String,
    list_ids: String,
    tag_ids: String,
    attachments: String,
    cover_attachment_id: Option<i64>,
    github: String,
}

fn json<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, Error> {
    serde_json::from_str(value).map_err(Error::internal)
}

impl TryFrom<EntryRow> for Entry {
    type Error = Error;
    fn try_from(row: EntryRow) -> Result<Self, Error> {
        let card_type = match row.card_type.as_str() {
            "regular" => CardType::Regular,
            "illustration" => CardType::Illustration,
            value => {
                return Err(Error::internal(format!(
                    "invalid stored card type: {value}"
                )));
            }
        };
        Ok(Self {
            id: row.id,
            collection_id: row.collection_id,
            content: EntryInput {
                title: row.title,
                subtitle: row.subtitle,
                description: row.description,
                card_type,
                links: json(&row.links)?,
                author_ids: json(&row.author_ids)?,
                list_ids: json(&row.list_ids)?,
                tag_ids: json(&row.tag_ids)?,
            },
            attachments: json(&row.attachments)?,
            cover_attachment_id: row.cover_attachment_id,
            github: json(&row.github)?,
        })
    }
}

pub(crate) async fn entry(conn: &mut SqliteConnection, id: i64) -> Result<Entry, Error> {
    sqlx::query_as::<_, EntryRow>("SELECT * FROM entry_view WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("entry"))?
        .try_into()
}

pub(crate) async fn entries(
    conn: &mut SqliteConnection,
    collection: i64,
    list: Option<i64>,
    q: &str,
    after_id: i64,
    limit: i64,
) -> Result<Vec<Entry>, Error> {
    // Validate scope and read all projections in the same snapshot.
    let mut tx = conn.begin().await?;
    require_collection(&mut tx, collection).await?;
    if let Some(list) = list {
        let owner =
            sqlx::query_scalar::<_, i64>("SELECT collection_id FROM active_lists WHERE id = ?")
                .bind(list)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| Error::missing("list"))?;
        if owner != collection {
            return Err(Error::bad("list reference must belong to this collection"));
        }
    }
    let rows = sqlx::query_as::<_, EntryRow>("SELECT * FROM entry_view e WHERE e.collection_id = ?1
        AND (?2 IS NULL OR EXISTS (SELECT 1 FROM entry_lists WHERE entry_id = e.id AND list_id = ?2))
        AND (?3 = '' OR instr(lower(e.title), lower(?3)) > 0 OR instr(lower(e.subtitle), lower(?3)) > 0
            OR (e.subtitle <> '' AND instr(lower(e.title || ' - ' || e.subtitle), lower(?3)) > 0)
            OR instr(lower(e.description), lower(?3)) > 0
            OR EXISTS (SELECT 1 FROM entry_tags et JOIN tags t ON t.id = et.tag_id
                WHERE et.entry_id = e.id AND (instr(lower(t.name), lower(?3)) > 0 OR EXISTS (
                    SELECT 1 FROM tag_aliases a WHERE a.tag_id = t.id AND instr(lower(a.value), lower(?3)) > 0))))
        AND e.id > ?4 ORDER BY e.id LIMIT ?5").bind(collection).bind(list).bind(q.trim()).bind(after_id).bind(limit)
        .fetch_all(&mut *tx).await?;
    tx.commit().await?;
    rows.into_iter().map(Entry::try_from).collect()
}
