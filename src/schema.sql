CREATE TABLE collections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL
);
CREATE TABLE lists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    UNIQUE (collection_id, id)
);
CREATE TABLE tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    UNIQUE (collection_id, id)
);
CREATE TABLE tag_aliases (
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    locale TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (tag_id, position)
);
CREATE TABLE authors (
    id TEXT PRIMARY KEY NOT NULL CHECK (
        id GLOB '[a-z]*' AND id NOT GLOB '*[^a-z0-9_]*'
        AND id NOT GLOB '*__*' AND id NOT GLOB '*_'
    ),
    name TEXT NOT NULL,
    url TEXT NOT NULL
);
CREATE TABLE entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    card_type TEXT NOT NULL CHECK (card_type IN ('regular', 'illustration')),
    cover_attachment_id INTEGER REFERENCES attachments(id) ON DELETE SET NULL,
    UNIQUE (collection_id, id)
);
CREATE TABLE entry_links (
    entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    url TEXT NOT NULL,
    PRIMARY KEY (entry_id, position)
);
CREATE TABLE entry_authors (
    entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    author_id TEXT NOT NULL REFERENCES authors(id) ON DELETE RESTRICT,
    PRIMARY KEY (entry_id, author_id),
    UNIQUE (entry_id, position)
);
CREATE INDEX author_references ON entry_authors(author_id);
CREATE TABLE entry_lists (
    collection_id INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    list_id INTEGER NOT NULL,
    PRIMARY KEY (entry_id, list_id),
    FOREIGN KEY (collection_id, entry_id) REFERENCES entries(collection_id, id) ON DELETE CASCADE,
    FOREIGN KEY (collection_id, list_id) REFERENCES lists(collection_id, id) ON DELETE CASCADE
);
CREATE INDEX list_references ON entry_lists(list_id);
CREATE TABLE entry_tags (
    collection_id INTEGER NOT NULL,
    entry_id INTEGER NOT NULL,
    tag_id INTEGER NOT NULL,
    PRIMARY KEY (entry_id, tag_id),
    FOREIGN KEY (collection_id, entry_id) REFERENCES entries(collection_id, id) ON DELETE CASCADE,
    FOREIGN KEY (collection_id, tag_id) REFERENCES tags(collection_id, id) ON DELETE CASCADE
);
CREATE INDEX tag_references ON entry_tags(tag_id);
CREATE TABLE attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    size INTEGER NOT NULL CHECK (size >= 0),
    storage_key TEXT NOT NULL UNIQUE,
    preview_kind TEXT CHECK (preview_kind IN ('image', 'audio', 'video', 'pdf', 'text')),
    media_type TEXT,
    CHECK ((preview_kind IS NULL) = (media_type IS NULL))
);
CREATE INDEX entry_attachments ON attachments(entry_id);
CREATE TRIGGER cover_insert_check BEFORE INSERT ON entries
WHEN NEW.cover_attachment_id IS NOT NULL
BEGIN
    -- A new entry cannot yet have an attachment.
    SELECT RAISE(ABORT, 'cover must be an image attachment of the entry');
END;
CREATE TRIGGER cover_update_check BEFORE UPDATE OF cover_attachment_id ON entries
WHEN NEW.cover_attachment_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM attachments
    WHERE id = NEW.cover_attachment_id AND entry_id = NEW.id AND preview_kind = 'image'
)
BEGIN
    SELECT RAISE(ABORT, 'cover must be an image attachment of the entry');
END;
CREATE TABLE github_repos (
    owner TEXT NOT NULL,
    repo TEXT NOT NULL,
    stars INTEGER CHECK (stars >= 0),
    last_commit_at TEXT,
    fetched_at INTEGER,
    failed INTEGER NOT NULL DEFAULT 0 CHECK (failed IN (0, 1)),
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (owner, repo),
    CHECK ((stars IS NULL) = (last_commit_at IS NULL) AND (stars IS NULL) = (fetched_at IS NULL))
);
CREATE TABLE entry_github (
    entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    owner TEXT NOT NULL,
    repo TEXT NOT NULL,
    PRIMARY KEY (entry_id, owner, repo),
    FOREIGN KEY (owner, repo) REFERENCES github_repos(owner, repo)
);
CREATE INDEX github_references ON entry_github(owner, repo);
CREATE TABLE github_rate_limit (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    retry_at INTEGER NOT NULL
);
CREATE VIEW entry_view AS
SELECT e.id, e.collection_id, e.title, e.description, e.card_type, e.cover_attachment_id,
    (SELECT json_group_array(url ORDER BY position) FROM entry_links WHERE entry_id = e.id) AS links,
    (SELECT json_group_array(author_id ORDER BY position) FROM entry_authors WHERE entry_id = e.id) AS author_ids,
    (SELECT json_group_array(list_id ORDER BY list_id) FROM entry_lists WHERE entry_id = e.id) AS list_ids,
    (SELECT json_group_array(tag_id ORDER BY tag_id) FROM entry_tags WHERE entry_id = e.id) AS tag_ids,
    (SELECT json_group_array(json_object('id', id, 'name', name, 'size', size, 'preview_kind', preview_kind) ORDER BY id)
        FROM attachments WHERE entry_id = e.id) AS attachments,
    (SELECT json_group_array(json_object('owner', r.owner, 'repo', r.repo, 'stars', r.stars, 'last_commit_at', r.last_commit_at,
        'status', CASE
            WHEN r.fetched_at IS NOT NULL AND r.failed = 0 AND r.next_attempt_at > unixepoch() THEN 'ready'
            WHEN r.fetched_at IS NOT NULL THEN 'stale'
            WHEN r.failed = 1 THEN 'unavailable'
            ELSE 'pending'
        END) ORDER BY eg.position)
        FROM entry_github eg JOIN github_repos r USING (owner, repo) WHERE eg.entry_id = e.id) AS github
FROM entries e;
PRAGMA user_version = 1;
