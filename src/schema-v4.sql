CREATE TABLE share_jobs (
    id TEXT PRIMARY KEY NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('web', 'mcp_write', 'mcp_delete')),
    kind TEXT NOT NULL CHECK (kind IN ('export', 'import')),
    status TEXT NOT NULL CHECK (status IN ('queued_export', 'exporting', 'uploading',
        'queued_validation', 'validating', 'awaiting_confirmation', 'queued_import', 'importing',
        'completed', 'duplicate', 'failed', 'expired')),
    name TEXT NOT NULL,
    size INTEGER,
    uploaded_bytes INTEGER NOT NULL DEFAULT 0,
    sha256 TEXT,
    preview TEXT,
    error TEXT,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    expires_at INTEGER,
    cleaned INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX share_job_queue ON share_jobs(status, created_at);
CREATE INDEX share_job_expiration ON share_jobs(expires_at) WHERE expires_at IS NOT NULL;
CREATE TABLE share_snapshots (
    job_id TEXT PRIMARY KEY NOT NULL REFERENCES share_jobs(id) ON DELETE CASCADE,
    manifest TEXT NOT NULL
);
CREATE TABLE share_pins (
    job_id TEXT NOT NULL REFERENCES share_snapshots(job_id) ON DELETE CASCADE,
    attachment_id INTEGER NOT NULL,
    storage_key TEXT NOT NULL,
    PRIMARY KEY (job_id, attachment_id)
);
CREATE INDEX share_pinned_keys ON share_pins(storage_key);
CREATE TABLE share_imports (
    sha256 TEXT PRIMARY KEY NOT NULL,
    imported_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE VIEW share_job_view AS SELECT *,
    (expires_at IS NOT NULL AND expires_at <= unixepoch()) AS past, rowid AS sequence
    FROM share_jobs;
PRAGMA user_version = 4;
