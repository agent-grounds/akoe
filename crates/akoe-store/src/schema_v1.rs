//! Version 1 of the schema: the record tables of §AR-store.2, the ledger tables
//! of §AR-store.3 and the cache tables of §AR-store.4.
//!
//! Every time is nanoseconds since the Unix epoch. A key Akoe issues comes from
//! an `AUTOINCREMENT` column, so it is never reused (§FS-names.1.3). `seq`
//! columns carry the account's observation sequence (§AR-rpc.2), which `wait`
//! compares.

/// The SQL that creates version 1 on an empty file.
pub(crate) const V1: &str = r#"
CREATE TABLE account (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    uuid TEXT NOT NULL,
    identity TEXT,
    epoch INTEGER NOT NULL DEFAULT 1 CHECK (epoch >= 1),
    grant_expires_at INTEGER,
    copied_at INTEGER,
    restored_at INTEGER,
    restored_copy TEXT,
    released_at INTEGER,
    seq INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE conversation (
    key INTEGER PRIMARY KEY AUTOINCREMENT,
    shape TEXT NOT NULL CHECK (shape IN ('thread', 'stream')),
    native TEXT,
    room TEXT,
    parent_unknown INTEGER NOT NULL DEFAULT 0,
    canonical INTEGER REFERENCES conversation(key),
    first_seen INTEGER NOT NULL,
    generation INTEGER NOT NULL DEFAULT 0,
    selected_at INTEGER,
    selected_version INTEGER
);
CREATE UNIQUE INDEX conversation_native ON conversation(shape, native)
    WHERE native IS NOT NULL;
CREATE INDEX conversation_canonical ON conversation(canonical);

CREATE TABLE unit (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation INTEGER NOT NULL REFERENCES conversation(key),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 1),
    kind TEXT NOT NULL CHECK (kind IN ('thread', 'episode', 'exchange')),
    opened_at INTEGER NOT NULL,
    scope TEXT,
    mode TEXT CHECK (mode IN ('all', 'addressed', 'none')),
    title TEXT,
    title_from INTEGER REFERENCES observed(id),
    updated_at INTEGER,
    sealed_at INTEGER,
    seal_reason TEXT CHECK (seal_reason IN ('closed', 'mode', 'scope')),
    retired_at INTEGER,
    retired_by INTEGER,
    retired_generation INTEGER,
    retired_seq INTEGER,
    purged_at INTEGER,
    UNIQUE (conversation, ordinal),
    CHECK ((sealed_at IS NULL) = (seal_reason IS NULL)),
    CHECK (kind != 'thread' OR sealed_at IS NULL)
);
CREATE UNIQUE INDEX unit_open ON unit(conversation) WHERE sealed_at IS NULL;

CREATE TABLE alias (
    native TEXT PRIMARY KEY,
    conversation INTEGER NOT NULL REFERENCES conversation(key),
    added_at INTEGER NOT NULL
);
CREATE INDEX alias_conversation ON alias(conversation);

CREATE TABLE person_alias (
    native TEXT PRIMARY KEY,
    person TEXT NOT NULL,
    added_at INTEGER NOT NULL
);
CREATE INDEX person_alias_person ON person_alias(person);

CREATE TABLE merge (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    a INTEGER NOT NULL REFERENCES conversation(key),
    b INTEGER NOT NULL REFERENCES conversation(key),
    found_at INTEGER NOT NULL,
    generation INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    CHECK (a < b)
);

CREATE TABLE observed (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    seq INTEGER NOT NULL UNIQUE,
    conversation INTEGER NOT NULL REFERENCES conversation(key),
    unit INTEGER REFERENCES unit(id),
    native_id TEXT NOT NULL,
    author TEXT NOT NULL,
    author_name TEXT,
    mine INTEGER NOT NULL,
    addresses_owner INTEGER NOT NULL,
    task TEXT CHECK (task IN ('open', 'resolved')),
    sent_at INTEGER NOT NULL,
    received_at INTEGER,
    generation INTEGER,
    operation INTEGER REFERENCES operation(number),
    words TEXT,
    attachments TEXT,
    UNIQUE (conversation, native_id)
);
CREATE INDEX observed_native ON observed(native_id);
CREATE INDEX observed_unit ON observed(unit);
CREATE INDEX observed_generation ON observed(conversation, generation);
CREATE INDEX observed_operation ON observed(operation);

CREATE TABLE revision (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    observed INTEGER NOT NULL REFERENCES observed(id),
    number INTEGER NOT NULL CHECK (number >= 2),
    words TEXT,
    at INTEGER NOT NULL,
    generation INTEGER NOT NULL,
    seq INTEGER NOT NULL UNIQUE,
    UNIQUE (observed, number)
);

CREATE TABLE tombstone (
    observed INTEGER PRIMARY KEY REFERENCES observed(id),
    at INTEGER NOT NULL,
    deletion_text TEXT,
    generation INTEGER NOT NULL,
    seq INTEGER NOT NULL UNIQUE
);

CREATE TABLE reaction (
    observed INTEGER NOT NULL REFERENCES observed(id),
    emoji TEXT NOT NULL,
    person TEXT NOT NULL,
    mine INTEGER NOT NULL,
    added_at INTEGER NOT NULL,
    removed_at INTEGER,
    seq INTEGER NOT NULL,
    PRIMARY KEY (observed, emoji, person)
);

CREATE TABLE operation (
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK (kind IN ('reply', 'send')),
    state TEXT NOT NULL
        CHECK (state IN ('admitted', 'attempting', 'accepted', 'rejected', 'unknown')),
    admitted_at INTEGER NOT NULL,
    attempting_at INTEGER,
    outcome_at INTEGER,
    conversation INTEGER NOT NULL REFERENCES conversation(key),
    generation INTEGER,
    caller_key TEXT,
    unit INTEGER REFERENCES unit(id),
    identity BLOB,
    identity_hash BLOB NOT NULL,
    payload TEXT,
    frozen BLOB,
    native_id TEXT,
    network_id TEXT,
    uid INTEGER NOT NULL,
    project TEXT,
    diagnosis TEXT,
    finding TEXT CHECK (finding IN ('sent', 'not-sent')),
    finding_at INTEGER,
    finding_by INTEGER,
    evidence TEXT,
    advanced INTEGER,
    advanced_seq INTEGER,
    seq INTEGER NOT NULL,
    outcome_seq INTEGER,
    purged_at INTEGER,
    CHECK (finding IS NULL OR state = 'unknown'),
    CHECK ((kind = 'send') = (caller_key IS NOT NULL))
);
CREATE UNIQUE INDEX operation_key ON operation(caller_key)
    WHERE caller_key IS NOT NULL AND state != 'rejected' AND finding IS NOT 'not-sent';
CREATE INDEX operation_destination ON operation(conversation, generation);
CREATE INDEX operation_native ON operation(native_id);
CREATE INDEX operation_network ON operation(network_id);

CREATE TABLE follow_up (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    operation INTEGER NOT NULL REFERENCES operation(number),
    kind TEXT NOT NULL CHECK (kind IN ('sent-filing', 'label')),
    target TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'done')),
    created_at INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    tried_at INTEGER,
    done_at INTEGER,
    UNIQUE (operation, kind)
);

CREATE TABLE gap (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    from_at INTEGER NOT NULL,
    to_at INTEGER NOT NULL,
    found_at INTEGER NOT NULL,
    acked_by INTEGER,
    acked_at INTEGER,
    receipt_until INTEGER,
    CHECK (from_at <= to_at)
);

CREATE TABLE trouble (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL
        CHECK (kind IN ('session-lost', 'expiring', 'quota-warning', 'quota-full')),
    found_at INTEGER NOT NULL,
    cleared_at INTEGER
);
CREATE UNIQUE INDEX trouble_open ON trouble(kind) WHERE cleared_at IS NULL;

CREATE TABLE cursor (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE mail_index (
    folder TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    message_id TEXT,
    refs TEXT NOT NULL,
    in_reply_to TEXT NOT NULL,
    subject TEXT,
    from_addrs TEXT NOT NULL,
    reply_to TEXT NOT NULL,
    to_addrs TEXT NOT NULL,
    cc_addrs TEXT NOT NULL,
    bcc_addrs TEXT NOT NULL,
    date INTEGER,
    internal_date INTEGER NOT NULL,
    size INTEGER NOT NULL,
    flags TEXT NOT NULL,
    bulk INTEGER NOT NULL,
    list_post TEXT,
    PRIMARY KEY (folder, uidvalidity, uid)
) WITHOUT ROWID;
CREATE INDEX mail_index_message_id ON mail_index(message_id);

CREATE TABLE mail_index_name (
    folder TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid INTEGER NOT NULL,
    native TEXT NOT NULL,
    FOREIGN KEY (folder, uidvalidity, uid)
        REFERENCES mail_index(folder, uidvalidity, uid) ON DELETE CASCADE
);
CREATE INDEX mail_index_name_native ON mail_index_name(native);
CREATE INDEX mail_index_name_row ON mail_index_name(folder, uidvalidity, uid);

CREATE TABLE chat_cache (
    observed INTEGER PRIMARY KEY REFERENCES observed(id),
    words TEXT,
    attachments TEXT,
    words_hash BLOB
);
"#;
