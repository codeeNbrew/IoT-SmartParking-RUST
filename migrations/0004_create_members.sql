-- expired_at NULL berarti member tidak punya masa berlaku.
CREATE TABLE members (
    member_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id       TEXT    NOT NULL UNIQUE,
    name          TEXT    NOT NULL,
    phone         TEXT,
    address       TEXT,
    plate_number  TEXT,
    is_active     INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    anti_passback INTEGER NOT NULL DEFAULT 1 CHECK (anti_passback IN (0, 1)),
    active_at     TEXT    NOT NULL,
    expired_at    TEXT,
    created_at    TEXT    NOT NULL,
    updated_at    TEXT    NOT NULL
);
