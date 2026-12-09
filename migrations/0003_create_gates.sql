CREATE TABLE gates (
    gate_id   INTEGER PRIMARY KEY AUTOINCREMENT,
    gate_name TEXT    NOT NULL UNIQUE,
    gate_sn   TEXT    NOT NULL UNIQUE,
    device_sn TEXT    NOT NULL,
    gate_type TEXT    NOT NULL CHECK (gate_type IN ('IN', 'OUT')),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1))
);

CREATE INDEX idx_gates_device_sn ON gates (device_sn);
