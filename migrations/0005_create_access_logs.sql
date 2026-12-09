-- card_id disimpan apa adanya agar kartu tak terdaftar tetap tercatat.
-- gate_status NULL untuk akses yang ditolak karena gate tidak dibuka.
CREATE TABLE access_logs (
    log_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    gate_id     INTEGER NOT NULL REFERENCES gates (gate_id),
    card_id     TEXT,
    member_id   INTEGER REFERENCES members (member_id) ON DELETE SET NULL,
    user_id     INTEGER REFERENCES users (user_id) ON DELETE SET NULL,
    source      TEXT    NOT NULL CHECK (source IN ('SCAN', 'MANUAL')),
    result      TEXT    NOT NULL CHECK (result IN ('GRANTED', 'DENIED')),
    reason      TEXT    CHECK (reason IN ('NOT_REGISTERED', 'INACTIVE', 'EXPIRED', 'ALREADY_INSIDE', 'NOT_INSIDE')),
    gate_status TEXT    CHECK (gate_status IN ('PENDING', 'OPENED', 'PASSED', 'TIMEOUT')),
    scanned_at  TEXT    NOT NULL,
    passed_at   TEXT
);

CREATE INDEX idx_access_logs_scanned_at ON access_logs (scanned_at);
CREATE INDEX idx_access_logs_card_id ON access_logs (card_id);
CREATE INDEX idx_access_logs_member_id ON access_logs (member_id);
