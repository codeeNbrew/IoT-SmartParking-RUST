-- Akun admin tidak di-seed di sini karena hash argon2 dibuat aplikasi saat start pertama.
INSERT INTO settings (key, value) VALUES
    ('timezone_offset', '+07:00'),
    ('mqtt_port', '1883'),
    ('enroll_timeout', '30');

-- Mengikuti default firmware ESP32: gate 2 nonaktif, sehingga anti-passback belum berlaku.
INSERT INTO gates (gate_name, gate_sn, device_sn, gate_type, is_active) VALUES
    ('Gate Masuk 1', 'GATE-IN-01', 'ESP-01', 'IN', 1),
    ('Gate Keluar 1', 'GATE-OUT-01', 'ESP-01', 'OUT', 0);
