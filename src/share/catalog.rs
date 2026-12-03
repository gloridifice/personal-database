use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io,
    path::Path,
};

use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use super::{
    Meter,
    archive::{self, Attachment, Checked, Collection, Entry, Manifest},
    disk_error, sync_dir,
};
use crate::{
    api::Error,
    store::{self, Author, Named, TagInput, WriteTarget},
};

pub(super) async fn snapshot(
    db: &SqlitePool,
    job: &str,
) -> Result<(String, HashMap<i64, String>), Error> {
    let mut tx = db.begin().await?;
    let json: Option<String> =
        sqlx::query_scalar("SELECT manifest FROM share_snapshots WHERE job_id = ?")
            .bind(job)
            .fetch_optional(&mut *tx)
            .await?;
    let json = match json {
        Some(json) => json,
        None => {
            let authors = sqlx::query_as::<_, Author>("SELECT * FROM authors ORDER BY id")
                .fetch_all(&mut *tx)
                .await?;
            let collections =
                sqlx::query_as::<_, Named>("SELECT * FROM active_collections ORDER BY id")
                    .fetch_all(&mut *tx)
                    .await?;
            let mut portable = Vec::new();
            for collection in collections {
                let lists = sqlx::query_as::<_, Named>(
                    "SELECT id, name FROM active_lists WHERE collection_id = ? ORDER BY id",
                )
                .bind(collection.id)
                .fetch_all(&mut *tx)
                .await?;
                let tags = store::tags(&mut tx, collection.id).await?;
                let entries = store::entries(&mut tx, collection.id, None, "", 0, i64::MAX)
                    .await?
                    .into_iter()
                    .map(|e| Entry {
                        id: e.id,
                        content: e.content,
                        cover_attachment_id: e.cover_attachment_id,
                        attachments: e
                            .attachments
                            .into_iter()
                            .map(|a| Attachment {
                                id: a.id,
                                name: a.name,
                                size: a.size as u64,
                            })
                            .collect(),
                    })
                    .collect();
                portable.push(Collection {
                    id: collection.id,
                    name: collection.name,
                    lists,
                    tags,
                    entries,
                });
            }
            let json = Manifest::new(authors, portable).json()?;
            sqlx::query("INSERT INTO share_snapshots (job_id, manifest) VALUES (?, ?)")
                .bind(job)
                .bind(&json)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO share_pins (job_id, attachment_id, storage_key)
                         SELECT ?, a.id, a.storage_key FROM attachments a JOIN active_entries e ON e.id = a.entry_id")
                .bind(job).execute(&mut *tx).await?;
            json
        }
    };
    let keys = sqlx::query_as::<_, (i64, String)>(
        "SELECT attachment_id, storage_key FROM share_pins WHERE job_id = ?",
    )
    .bind(job)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    tx.commit().await?;
    Ok((json, keys))
}

pub(super) async fn release_snapshot(
    conn: &mut SqliteConnection,
    job: &str,
) -> Result<Vec<String>, Error> {
    let keys = sqlx::query_scalar("SELECT storage_key FROM share_pins WHERE job_id = ?")
        .bind(job)
        .fetch_all(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM share_snapshots WHERE job_id = ?")
        .bind(job)
        .execute(conn)
        .await?;
    Ok(keys)
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Counts {
    collections: usize,
    lists: usize,
    tags: usize,
    authors: usize,
    entries: usize,
    attachments: usize,
}

#[derive(Deserialize, Serialize)]
struct Rename {
    from: String,
    to: String,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Preview {
    pub id: String,
    counts: Counts,
    renamed_collections: usize,
    remapped_authors: usize,
    reused_authors: usize,
    collection_examples: Vec<Rename>,
    author_examples: Vec<Rename>,
}

#[derive(Serialize)]
struct AuthorPlan {
    id: String,
    reuse: bool,
}

pub(super) struct Plan {
    names: Vec<String>,
    authors: Vec<AuthorPlan>,
    pub preview: Preview,
}

impl Preview {
    pub fn steps(&self) -> u64 {
        let c = &self.counts;
        (c.collections + c.authors + c.lists + c.tags + c.entries + 2 * c.attachments) as u64
    }
}

pub(super) async fn plan(conn: &mut SqliteConnection, manifest: &Manifest) -> Result<Plan, Error> {
    // Reserve even recycled names so a later restore does not introduce a collision.
    let mut used_names: HashSet<String> =
        sqlx::query_scalar::<_, String>("SELECT name FROM collections")
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .collect();
    let local_authors: HashMap<_, _> = sqlx::query_as::<_, Author>("SELECT * FROM authors")
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|a| (a.id, (a.name, a.url)))
        .collect();
    let package_names: HashSet<_> = manifest.collections.iter().map(|c| c.name.trim()).collect();
    let package_ids: HashSet<_> = manifest.authors.iter().map(|a| a.id.as_str()).collect();
    let mut used_ids: HashSet<_> = local_authors.keys().cloned().collect();
    let mut counters = HashMap::<&str, usize>::new();
    let mut names = Vec::new();
    let mut authors = Vec::new();
    let mut preview = Preview {
        id: String::new(),
        counts: Counts::default(),
        renamed_collections: 0,
        remapped_authors: 0,
        reused_authors: 0,
        collection_examples: Vec::new(),
        author_examples: Vec::new(),
    };
    for collection in &manifest.collections {
        let name = collection.name.trim();
        if used_names.insert(name.to_owned()) {
            names.push(name.to_owned());
        } else {
            let serial = counters.entry(name).or_insert(0);
            let name_after = loop {
                *serial += 1;
                let candidate = if *serial == 1 {
                    format!("{name}（导入）")
                } else {
                    format!("{name}（导入 {serial}）")
                };
                if !package_names.contains(candidate.as_str())
                    && used_names.insert(candidate.clone())
                {
                    break candidate;
                }
            };
            preview.renamed_collections += 1;
            example(&mut preview.collection_examples, name, &name_after);
            names.push(name_after);
        }
        preview.counts.collections += 1;
        preview.counts.lists += collection.lists.len();
        preview.counts.tags += collection.tags.len();
        preview.counts.entries += collection.entries.len();
        preview.counts.attachments += collection
            .entries
            .iter()
            .map(|e| e.attachments.len())
            .sum::<usize>();
    }
    for author in &manifest.authors {
        let original = &author.id;
        let (id, reuse) = match local_authors.get(original) {
            None => (original.clone(), false),
            Some((name, url)) if name == author.name.trim() && url == author.url.trim() => {
                preview.reused_authors += 1;
                (original.clone(), true)
            }
            Some(_) => {
                let id = (1..)
                    .find_map(|serial| {
                        let candidate = if serial == 1 {
                            format!("{original}_imported")
                        } else {
                            format!("{original}_imported_{serial}")
                        };
                        (!package_ids.contains(candidate.as_str())
                            && used_ids.insert(candidate.clone()))
                        .then_some(candidate)
                    })
                    .expect("at least one author suffix is unused");
                preview.remapped_authors += 1;
                example(&mut preview.author_examples, original, &id);
                (id, false)
            }
        };
        authors.push(AuthorPlan { id, reuse });
        preview.counts.authors += 1;
    }
    let plan_json = serde_json::to_vec(&(&names, &authors)).map_err(Error::internal)?;
    preview.id = archive::sha256(&plan_json);
    Ok(Plan {
        names,
        authors,
        preview,
    })
}

fn example(examples: &mut Vec<Rename>, from: &str, to: &str) {
    if examples.len() < 20 {
        examples.push(Rename {
            from: from.to_owned(),
            to: to.to_owned(),
        });
    }
}

pub(super) fn install_files(
    manifest: &Manifest,
    source: &Path,
    dest: &Path,
    installed: &mut HashMap<i64, String>,
    meter: &Meter,
) -> Result<(), Error> {
    for attachment in manifest.files() {
        let key = format!("{}.blob", Uuid::new_v4());
        let target = dest.join(&key);
        let staged = archive::staged_file(source, attachment.id);
        if fs::hard_link(&staged, &target).is_ok() {
            installed.insert(attachment.id, key);
        } else {
            // Some data paths span volumes or do not support hard links.
            let mut original = File::open(staged)?;
            let mut file = File::create_new(target).map_err(disk_error)?;
            installed.insert(attachment.id, key);
            if io::copy(&mut original, &mut file).map_err(disk_error)? != attachment.size {
                return Err(Error::bad("validated attachment changed on disk"));
            }
            file.sync_all().map_err(disk_error)?;
        }
        meter.add(1);
    }
    sync_dir(dest)?;
    Ok(())
}

pub(super) async fn insert(
    conn: &mut SqliteConnection,
    checked: Checked,
    plan: &Plan,
    files: &HashMap<i64, String>,
    meter: &Meter,
) -> Result<(), Error> {
    let mut author_ids = HashMap::new();
    for (author, target) in checked.manifest.authors.into_iter().zip(&plan.authors) {
        if !target.reuse {
            sqlx::query("INSERT INTO authors (id, name, url) VALUES (?, ?, ?)")
                .bind(&target.id)
                .bind(author.name.trim())
                .bind(author.url.trim())
                .execute(&mut *conn)
                .await?;
        }
        author_ids.insert(author.id, &target.id);
        meter.add(1);
    }
    for (collection, name) in checked.manifest.collections.into_iter().zip(&plan.names) {
        let collection_id: i64 =
            sqlx::query_scalar("INSERT INTO collections (name) VALUES (?) RETURNING id")
                .bind(name)
                .fetch_one(&mut *conn)
                .await?;
        meter.add(1);
        let mut lists = HashMap::new();
        let mut tags = HashMap::new();
        for list in collection.lists {
            let id: i64 = sqlx::query_scalar(
                "INSERT INTO lists (collection_id, name) VALUES (?, ?) RETURNING id",
            )
            .bind(collection_id)
            .bind(list.name.trim())
            .fetch_one(&mut *conn)
            .await?;
            lists.insert(list.id, id);
            meter.add(1);
        }
        for tag in collection.tags {
            let saved = store::save_tag(
                conn,
                WriteTarget::NewIn(collection_id),
                TagInput {
                    name: tag.name,
                    aliases: tag.aliases,
                },
            )
            .await?;
            tags.insert(tag.id, saved.id);
            meter.add(1);
        }
        for mut entry in collection.entries {
            for id in &mut entry.content.author_ids {
                *id = author_ids[id].clone();
            }
            for id in &mut entry.content.list_ids {
                *id = lists[id];
            }
            for id in &mut entry.content.tag_ids {
                *id = tags[id];
            }
            let saved =
                store::save_entry(conn, WriteTarget::NewIn(collection_id), entry.content).await?;
            let mut cover = None;
            for file in entry.attachments {
                let (kind, mime) = checked
                    .media
                    .get(&file.id)
                    .map(|(k, m)| (Some(k), Some(m)))
                    .unwrap_or_default();
                let id = sqlx::query_scalar::<_, i64>("INSERT INTO attachments
                    (entry_id, name, size, storage_key, preview_kind, media_type) VALUES (?, ?, ?, ?, ?, ?) RETURNING id")
                    .bind(saved.id).bind(file.name).bind(file.size as i64).bind(&files[&file.id])
                    .bind(kind).bind(mime).fetch_one(&mut *conn).await?;
                if Some(file.id) == entry.cover_attachment_id {
                    cover = Some(id);
                }
                meter.add(1);
            }
            if let Some(cover) = cover {
                sqlx::query("UPDATE entries SET cover_attachment_id = ? WHERE id = ?")
                    .bind(cover)
                    .bind(saved.id)
                    .execute(&mut *conn)
                    .await?;
            }
            meter.add(1);
        }
    }
    Ok(())
}
