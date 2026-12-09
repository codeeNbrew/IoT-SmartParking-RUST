CREATE TABLE transactions (
    trx_id      INTEGER PRIMARY KEY AUTOINCREMENT,
    member_id   INTEGER NOT NULL REFERENCES members (member_id),
    in_gate_id  INTEGER NOT NULL REFERENCES gates (gate_id),
    out_gate_id INTEGER REFERENCES gates (gate_id),
    in_log_id   INTEGER NOT NULL UNIQUE REFERENCES access_logs (log_id),
    out_log_id  INTEGER UNIQUE REFERENCES access_logs (log_id),
    in_time     TEXT    NOT NULL,
    out_time    TEXT
);

-- Mempercepat pencarian sesi terbuka untuk anti-passback.
CREATE INDEX idx_transactions_open ON transactions (member_id) WHERE out_time IS NULL;
