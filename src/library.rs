//! Operations shared by the JSON API and MCP.
use std::collections::BTreeMap;

use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::TryStreamExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

use crate::{
    App,
    api::Error,
    attachments,
    store::{
        self, Attachment, Author, AuthorUpdate, CardType, Entry, EntryInput, Named, Store, Tag,
        TagInput, WriteTarget,
    },
    trash::{self, Kind as TrashKind},
};

#[derive(Clone, Copy)]
pub(crate) enum NamedKind {
    Collection,
    List,
}

impl NamedKind {
    fn name(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::List => "list",
        }
    }
}

pub(crate) async fn named(
    conn: &mut SqliteConnection,
    kind: NamedKind,
    id: i64,
) -> Result<Named, Error> {
    let sql = match kind {
        NamedKind::Collection => "SELECT id, name FROM active_collections WHERE id = ?",
        NamedKind::List => "SELECT id, name FROM active_lists WHERE id = ?",
    };
    sqlx::query_as(sql)
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing(kind.name()))
}

pub(crate) async fn list_owner(conn: &mut SqliteConnection, id: i64) -> Result<i64, Error> {
    sqlx::query_scalar("SELECT collection_id FROM active_lists WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("list"))
}

pub(crate) async fn create_named(
    store: &Store,
    collection: Option<i64>,
    name: &str,
) -> Result<Named, Error> {
    let name = store::required(name, "name")?;
    if let Some(collection) = collection {
        let mut tx = store.db.begin().await?;
        store::require_collection(&mut tx, collection).await?;
        let list = sqlx::query_as(
            "INSERT INTO lists (collection_id, name) VALUES (?, ?) RETURNING id, name",
        )
        .bind(collection)
        .bind(name)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(list)
    } else {
        Ok(
            sqlx::query_as("INSERT INTO collections (name) VALUES (?) RETURNING id, name")
                .bind(name)
                .fetch_one(&store.db)
                .await?,
        )
    }
}

pub(crate) async fn rename(
    store: &Store,
    kind: NamedKind,
    id: i64,
    name: &str,
    expected: Option<&str>,
) -> Result<Named, Error> {
    let name = store::required(name, "name")?;
    let sql = match kind {
        NamedKind::Collection => {
            "UPDATE collections SET name = ? WHERE id = ? AND trashed_at IS NULL RETURNING id, name"
        }
        NamedKind::List => {
            "UPDATE lists SET name = ? WHERE id = ? AND id IN (SELECT id FROM active_lists) RETURNING id, name"
        }
    };
    let mut tx = store.db.begin().await?;
    if let Some(expected) = expected {
        check_version(&version(&named(&mut tx, kind, id).await?)?, expected)?;
    }
    let row = sqlx::query_as(sql)
        .bind(name)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::missing(kind.name()))?;
    tx.commit().await?;
    Ok(row)
}

pub(crate) async fn tag(conn: &mut SqliteConnection, id: i64) -> Result<(i64, Tag), Error> {
    let (collection_id, name, aliases): (i64, String, String) = sqlx::query_as(
        "SELECT collection_id, name, (SELECT json_group_array(json_object('locale', locale, 'value', value) ORDER BY position) FROM tag_aliases WHERE tag_id = tags.id) FROM tags WHERE id = ? AND collection_id IN (SELECT id FROM active_collections)",
    ).bind(id).fetch_optional(conn).await?.ok_or_else(|| Error::missing("tag"))?;
    Ok((
        collection_id,
        Tag {
            id,
            name,
            aliases: serde_json::from_str(&aliases).map_err(Error::internal)?,
        },
    ))
}

pub(crate) async fn save_tag(
    store: &Store,
    target: WriteTarget,
    input: TagInput,
    expected: Option<&str>,
) -> Result<Tag, Error> {
    let mut tx = store.db.begin().await?;
    if let WriteTarget::Existing(id) = &target {
        let (_, current) = tag(&mut tx, *id).await?;
        if let Some(expected) = expected {
            check_version(&version(&current)?, expected)?;
        }
    }
    let tag = store::save_tag(&mut tx, target, input).await?;
    tx.commit().await?;
    Ok(tag)
}

pub(crate) async fn authors(store: &Store) -> Result<Vec<Author>, Error> {
    Ok(
        sqlx::query_as("SELECT id, name, url FROM authors ORDER BY id")
            .fetch_all(&store.db)
            .await?,
    )
}

pub(crate) async fn author(conn: &mut SqliteConnection, id: &str) -> Result<Author, Error> {
    sqlx::query_as("SELECT id, name, url FROM authors WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("author"))
}

pub(crate) async fn create_author(store: &Store, mut body: Author) -> Result<Author, Error> {
    store::author_id(&body.id)?;
    body.name = store::required(&body.name, "name")?;
    body.url = store::author_url(&body.url)?;
    sqlx::query("INSERT INTO authors (id, name, url) VALUES (?, ?, ?)")
        .bind(&body.id)
        .bind(&body.name)
        .bind(&body.url)
        .execute(&store.db)
        .await
        .map_err(|error| {
            if error
                .as_database_error()
                .is_some_and(|e| e.is_unique_violation())
            {
                Error::new(StatusCode::CONFLICT, "author ID already exists")
            } else {
                error.into()
            }
        })?;
    Ok(body)
}

pub(crate) async fn update_author(
    store: &Store,
    id: &str,
    body: AuthorUpdate,
    expected: Option<&str>,
) -> Result<Author, Error> {
    let name = store::required(&body.name, "name")?;
    let url = store::author_url(&body.url)?;
    let mut tx = store.db.begin().await?;
    if let Some(expected) = expected {
        check_version(&version(&author(&mut tx, id).await?)?, expected)?;
    }
    let result =
        sqlx::query_as("UPDATE authors SET name = ?, url = ? WHERE id = ? RETURNING id, name, url")
            .bind(name)
            .bind(url)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::missing("author"))?;
    tx.commit().await?;
    Ok(result)
}

pub(crate) async fn save_entry(
    app: &App,
    target: WriteTarget,
    input: EntryInput,
) -> Result<Entry, Error> {
    let mut tx = app.store.db.begin().await?;
    let entry = store::save_entry(&mut tx, target, input).await?;
    tx.commit().await?;
    wake_github(app, &entry);
    Ok(entry)
}

fn wake_github(app: &App, entry: &Entry) {
    if !entry.github.is_empty() {
        app.github.wake();
    }
}

fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[derive(Default)]
pub(crate) struct EntryPatch {
    #[serde(deserialize_with = "present")]
    #[schemars(with = "String")]
    title: Option<String>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "String")]
    subtitle: Option<String>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "String")]
    description: Option<String>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "CardType")]
    card_type: Option<CardType>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "Vec<String>")]
    links: Option<Vec<String>>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "Vec<String>")]
    author_ids: Option<Vec<String>>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "Vec<i64>")]
    list_ids: Option<Vec<i64>>,
    #[serde(deserialize_with = "present")]
    #[schemars(with = "Vec<i64>")]
    tag_ids: Option<Vec<i64>>,
}

pub(crate) async fn patch_entry(
    app: &App,
    id: i64,
    expected: &str,
    patch: EntryPatch,
) -> Result<Entry, Error> {
    let mut tx = app.store.db.begin().await?;
    let previous = store::entry(&mut tx, id).await?;
    check_version(&entry_version(&previous)?, expected)?;
    let old = previous.content;
    let input = EntryInput {
        title: patch.title.unwrap_or(old.title),
        subtitle: patch.subtitle.unwrap_or(old.subtitle),
        description: patch.description.unwrap_or(old.description),
        card_type: patch.card_type.unwrap_or(old.card_type),
        links: patch.links.unwrap_or(old.links),
        author_ids: patch.author_ids.unwrap_or(old.author_ids),
        list_ids: patch.list_ids.unwrap_or(old.list_ids),
        tag_ids: patch.tag_ids.unwrap_or(old.tag_ids),
    };
    let entry = store::save_entry(&mut tx, WriteTarget::Existing(id), input).await?;
    tx.commit().await?;
    wake_github(app, &entry);
    Ok(entry)
}

pub(crate) fn entry_version(entry: &Entry) -> Result<String, Error> {
    // Background GitHub refreshes are not user edits.
    version(&(
        entry.id,
        entry.collection_id,
        &entry.content,
        &entry.attachments,
        entry.cover_attachment_id,
    ))
}

pub(crate) fn version(value: &impl Serialize) -> Result<String, Error> {
    let bytes = serde_json::to_vec(value).map_err(Error::internal)?;
    Ok(URL_SAFE_NO_PAD.encode(Sha256::digest(bytes)))
}

pub(crate) fn check_version(actual: &str, expected: &str) -> Result<(), Error> {
    if actual != expected {
        return Err(Error::new(
            StatusCode::CONFLICT,
            "object changed; read it again before updating",
        ));
    }
    Ok(())
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum Target {
    Collection(i64),
    List(i64),
    Tag(i64),
    Author(String),
    Entry(i64),
    Attachment(i64),
}

impl Target {
    fn recyclable(&self) -> Option<(TrashKind, i64)> {
        match *self {
            Self::Collection(id) => Some((TrashKind::Collection, id)),
            Self::List(id) => Some((TrashKind::List, id)),
            Self::Entry(id) => Some((TrashKind::Entry, id)),
            _ => None,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Collection(_) => "collection",
            Self::List(_) => "list",
            Self::Tag(_) => "tag",
            Self::Author(_) => "author",
            Self::Entry(_) => "entry",
            Self::Attachment(_) => "attachment",
        }
    }

    fn sql(&self) -> (&'static str, &'static str, Option<&'static str>) {
        // Effects list only collateral changes, not the target itself.
        match self {
            Self::Collection(_) => (
                "DELETE FROM collections WHERE id = ?",
                "SELECT 'entries' AS kind, id FROM entries WHERE collection_id = ?1
                 UNION ALL SELECT 'lists', id FROM lists WHERE collection_id = ?1
                 UNION ALL SELECT 'tags', id FROM tags WHERE collection_id = ?1
                 UNION ALL SELECT 'attachments', a.id FROM attachments a JOIN entries e ON e.id = a.entry_id WHERE e.collection_id = ?1 ORDER BY kind, id",
                Some("SELECT a.storage_key FROM attachments a JOIN entries e ON e.id = a.entry_id WHERE e.collection_id = ?"),
            ),
            Self::List(_) => ("DELETE FROM lists WHERE id = ?", "SELECT 'entries_unlinked', entry_id FROM entry_lists WHERE list_id = ? ORDER BY entry_id", None),
            Self::Tag(_) => ("DELETE FROM tags WHERE id = ?", "SELECT CASE WHEN e.id IS NULL THEN 'recycled_entries_unlinked' ELSE 'entries_unlinked' END, et.entry_id FROM entry_tags et LEFT JOIN active_entries e ON e.id = et.entry_id WHERE et.tag_id = ? ORDER BY et.entry_id", None),
            Self::Author(_) => ("DELETE FROM authors WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM entry_authors WHERE author_id = ?1)", "SELECT CASE WHEN e.id IS NULL THEN 'recycled_entries_blocking_delete' ELSE 'entries_blocking_delete' END, ea.entry_id FROM entry_authors ea LEFT JOIN active_entries e ON e.id = ea.entry_id WHERE ea.author_id = ? ORDER BY ea.entry_id", None),
            Self::Entry(_) => ("DELETE FROM entries WHERE id = ?", "SELECT 'attachments', id FROM attachments WHERE entry_id = ? ORDER BY id", Some("SELECT storage_key FROM attachments WHERE entry_id = ?")),
            Self::Attachment(_) => ("DELETE FROM attachments WHERE id = ?", "SELECT 'covers_cleared', id FROM entries WHERE cover_attachment_id = ? ORDER BY id", Some("SELECT storage_key FROM attachments WHERE id = ?")),
        }
    }

    fn numeric_id(&self) -> i64 {
        match *self {
            Self::Collection(id)
            | Self::List(id)
            | Self::Tag(id)
            | Self::Entry(id)
            | Self::Attachment(id) => id,
            Self::Author(_) => unreachable!("authors use string IDs"),
        }
    }
}

#[derive(Default, Serialize)]
pub(crate) struct Impact {
    count: usize,
    sample_ids: Vec<i64>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeleteAction {
    MoveToTrash,
    Permanent,
}

#[derive(Serialize)]
pub(crate) struct DeletePreview {
    pub(crate) object: Value,
    action: DeleteAction,
    pub(crate) effects: BTreeMap<String, Impact>,
    pub(crate) blocked: bool,
    #[serde(skip)]
    pub(crate) fingerprint: String,
}

pub(crate) async fn preview_delete(store: &Store, target: &Target) -> Result<DeletePreview, Error> {
    let mut tx = store.db.begin().await?;
    let preview = deletion_snapshot(&mut tx, target).await?;
    tx.commit().await?;
    Ok(preview)
}

async fn deletion_snapshot(
    conn: &mut SqliteConnection,
    target: &Target,
) -> Result<DeletePreview, Error> {
    let (object, revision) = match target {
        Target::Collection(id) => (json!(named(conn, NamedKind::Collection, *id).await?), None),
        Target::List(id) => (json!(named(conn, NamedKind::List, *id).await?), None),
        Target::Tag(id) => (json!(tag(conn, *id).await?.1), None),
        Target::Author(id) => (json!(author(conn, id).await?), None),
        Target::Entry(id) => {
            let entry = store::entry(conn, *id).await?;
            (
                json!({"id": id, "title": entry.content.title}),
                Some(entry_version(&entry)?),
            )
        }
        Target::Attachment(id) => (json!(attachment(conn, *id).await?), None),
    };
    let action = if target.recyclable().is_some() {
        DeleteAction::MoveToTrash
    } else {
        DeleteAction::Permanent
    };
    impact_snapshot(conn, target, object, revision.as_deref(), action).await
}

pub(crate) async fn impact_snapshot(
    conn: &mut SqliteConnection,
    target: &Target,
    object: Value,
    revision: Option<&str>,
    action: DeleteAction,
) -> Result<DeletePreview, Error> {
    let mut hash = Sha256::new();
    hash.update(version(&(target, &object, revision, action))?.as_bytes());
    let sql = match (action, target) {
        (DeleteAction::MoveToTrash, Target::Collection(_)) =>
            "SELECT 'entries' AS kind, id FROM active_entries WHERE collection_id = ?1
             UNION ALL SELECT 'lists', id FROM active_lists WHERE collection_id = ?1
             UNION ALL SELECT 'tags', id FROM tags WHERE collection_id = ?1
             UNION ALL SELECT 'attachments', a.id FROM attachments a JOIN active_entries e ON e.id = a.entry_id WHERE e.collection_id = ?1 ORDER BY kind, id",
        (DeleteAction::MoveToTrash, Target::List(_)) =>
            "SELECT 'entries_hidden_from_list', entry_id FROM entry_lists el JOIN active_entries e ON e.id = el.entry_id WHERE list_id = ? ORDER BY entry_id",
        _ => target.sql().1,
    };
    let query = sqlx::query_as::<_, (String, i64)>(sql);
    let mut rows = match target {
        Target::Author(id) => query.bind(id),
        _ => query.bind(target.numeric_id()),
    }
    .fetch(conn);
    let mut effects = BTreeMap::<String, Impact>::new();
    while let Some((kind, id)) = rows.try_next().await? {
        // Row types are fixed ASCII constants; length and fixed-width ID frame each row.
        hash.update([kind.len() as u8]);
        hash.update(kind.as_bytes());
        hash.update(id.to_le_bytes());
        let show_sample = !kind.starts_with("recycled_");
        let impact = effects.entry(kind).or_default();
        impact.count += 1;
        if show_sample && impact.sample_ids.len() < 20 {
            impact.sample_ids.push(id);
        }
    }
    let blocked = effects.contains_key("entries_blocking_delete")
        || effects.contains_key("recycled_entries_blocking_delete");
    Ok(DeletePreview {
        object,
        action,
        effects,
        blocked,
        fingerprint: URL_SAFE_NO_PAD.encode(hash.finalize()),
    })
}

pub(crate) async fn delete(
    store: &Store,
    target: &Target,
    expected: Option<&str>,
) -> Result<(), Error> {
    let mut tx = store.db.begin().await?;
    if let Some(expected) = expected {
        let latest = deletion_snapshot(&mut tx, target).await?;
        if latest.fingerprint != expected {
            return Err(Error::new(
                StatusCode::CONFLICT,
                "deletion impact changed; preview it again",
            ));
        }
    }
    if let Some((kind, id)) = target.recyclable() {
        trash::move_to_trash(&mut tx, kind, id).await?;
        tx.commit().await?;
        return Ok(());
    }
    // An old URL or MCP ID must not change the contents of a trashed owner.
    match target {
        Target::Tag(id) => {
            tag(&mut tx, *id).await?;
        }
        Target::Attachment(id) => {
            attachment(&mut tx, *id).await?;
        }
        _ => {}
    }
    let keys = permanent_delete(&mut tx, target).await?;
    tx.commit().await?;
    remove_files(store, keys).await;
    Ok(())
}

pub(crate) async fn permanent_delete(
    conn: &mut SqliteConnection,
    target: &Target,
) -> Result<Vec<String>, Error> {
    let (statement, _, files) = target.sql();
    let keys = if let Some(files) = files {
        sqlx::query_scalar::<_, String>(files)
            .bind(target.numeric_id())
            .fetch_all(&mut *conn)
            .await?
    } else {
        Vec::new()
    };
    let query = sqlx::query(statement);
    let deleted = match target {
        Target::Author(id) => query.bind(id),
        _ => query.bind(target.numeric_id()),
    }
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if deleted == 0 {
        if let Target::Author(id) = target {
            author(conn, id).await?;
            return Err(Error::new(
                StatusCode::CONFLICT,
                "author is referenced by an entry",
            ));
        }
        return Err(Error::missing(target.kind()));
    }
    Ok(keys)
}

pub(crate) async fn remove_files(store: &Store, keys: Vec<String>) {
    for key in keys {
        attachments::remove_file(store.files.join(key)).await;
    }
}

pub(crate) async fn attachment(conn: &mut SqliteConnection, id: i64) -> Result<Attachment, Error> {
    sqlx::query_as("SELECT a.id, a.name, a.size, a.preview_kind FROM attachments a JOIN active_entries e ON e.id = a.entry_id WHERE a.id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| Error::missing("attachment"))
}
