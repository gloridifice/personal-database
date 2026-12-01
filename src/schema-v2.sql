ALTER TABLE entries ADD COLUMN subtitle TEXT NOT NULL DEFAULT '';

DROP VIEW entry_view;
CREATE VIEW entry_view AS
SELECT e.id, e.collection_id, e.title, e.subtitle, e.description, e.card_type, e.cover_attachment_id,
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
PRAGMA user_version = 2;
