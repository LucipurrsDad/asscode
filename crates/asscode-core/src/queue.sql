CREATE TABLE task (
    id INTEGER PRIMARY KEY,
    key TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    priority INTEGER NOT NULL CHECK (priority BETWEEN 0 AND 2),
    handoff_key TEXT,
    state TEXT NOT NULL DEFAULT 'queued'
        CHECK (state IN ('queued', 'starting', 'running', 'blocked', 'paused', 'failed',
                         'waiting_review', 'needs_revision', 'approved', 'archived', 'cancelled')),
    reason TEXT NOT NULL DEFAULT 'task queued',
    next_step INTEGER NOT NULL DEFAULT 0 CHECK (next_step BETWEEN 0 AND step_count),
    step_count INTEGER NOT NULL,
    definition TEXT NOT NULL,
    gameplay_report TEXT,
    worker_pid INTEGER,
    cancel_requested INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX task_admission ON task(state, priority, id);

CREATE TABLE dependency (
    task_key TEXT NOT NULL REFERENCES task(key),
    prerequisite TEXT NOT NULL REFERENCES task(key),
    PRIMARY KEY (task_key, prerequisite)
) WITHOUT ROWID, STRICT;

CREATE TABLE task_resource (
    task_key TEXT NOT NULL REFERENCES task(key),
    resource TEXT NOT NULL,
    PRIMARY KEY (task_key, resource)
) WITHOUT ROWID, STRICT;
CREATE INDEX resource_holders ON task_resource(resource, task_key);

CREATE TABLE step (
    task_key TEXT NOT NULL REFERENCES task(key),
    step_index INTEGER NOT NULL,
    kind TEXT NOT NULL,
    definition TEXT NOT NULL,
    PRIMARY KEY (task_key, step_index)
) WITHOUT ROWID, STRICT;

CREATE TABLE queue_event (
    sequence INTEGER PRIMARY KEY,
    task_key TEXT NOT NULL REFERENCES task(key),
    state TEXT NOT NULL,
    reason TEXT NOT NULL,
    step_index INTEGER NOT NULL,
    event_time INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE step_receipt (
    id INTEGER PRIMARY KEY,
    task_key TEXT NOT NULL REFERENCES task(key),
    step_index INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    artifact TEXT,
    event_time INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX receipts_by_task ON step_receipt(task_key, id);

PRAGMA user_version = 2;
