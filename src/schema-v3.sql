ALTER TABLE collections ADD COLUMN trashed_at INTEGER;
ALTER TABLE collections ADD COLUMN trash_id TEXT CHECK ((trash_id IS NULL) = (trashed_at IS NULL));
ALTER TABLE lists ADD COLUMN trashed_at INTEGER;
ALTER TABLE lists ADD COLUMN trash_id TEXT CHECK ((trash_id IS NULL) = (trashed_at IS NULL));
ALTER TABLE entries ADD COLUMN trashed_at INTEGER;
ALTER TABLE entries ADD COLUMN trash_id TEXT CHECK ((trash_id IS NULL) = (trashed_at IS NULL));

CREATE VIEW active_collections AS SELECT id, name FROM collections WHERE trashed_at IS NULL;
CREATE VIEW active_lists AS
SELECT l.id, l.collection_id, l.name FROM lists l JOIN active_collections c ON c.id = l.collection_id
WHERE l.trashed_at IS NULL;
CREATE VIEW active_entries AS
SELECT e.* FROM entries e JOIN active_collections c ON c.id = e.collection_id
WHERE e.trashed_at IS NULL;

DROP VIEW entry_view;
CREATE VIEW entry_view AS
SELECT e.id, e.collection_id, e.title, e.subtitle, e.description, e.card_type, e.cover_attachment_id,
    (SELECT json_group_array(url ORDER BY position) FROM entry_links WHERE entry_id = e.id) AS links,
    (SELECT json_group_array(author_id ORDER BY position) FROM entry_authors WHERE entry_id = e.id) AS author_ids,
    (SELECT json_group_array(el.list_id ORDER BY el.list_id) FROM entry_lists el
        JOIN active_lists l ON l.id = el.list_id WHERE el.entry_id = e.id) AS list_ids,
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
FROM active_entries e;

CREATE VIEW trash_items AS
SELECT 'collection' AS kind, id, name, NULL AS collection_name, trashed_at, trash_id
FROM collections WHERE trashed_at IS NOT NULL
UNION ALL
SELECT 'list', l.id, l.name, c.name, l.trashed_at, l.trash_id
FROM lists l JOIN active_collections c ON c.id = l.collection_id WHERE l.trashed_at IS NOT NULL
UNION ALL
SELECT 'entry', e.id, e.title, c.name, e.trashed_at, e.trash_id
FROM entries e JOIN active_collections c ON c.id = e.collection_id WHERE e.trashed_at IS NOT NULL;
PRAGMA user_version = 3;
