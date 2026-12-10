# MQTT Command

## Topic

| Topic | Arah | QoS | Retained |
|---|---|---|---|
| `sistemparking_kel5/{device_sn}/scan` | ESP32 → Aplikasi | 0 | Tidak |
| `sistemparking_kel5/{device_sn}/enroll` | ESP32 → Aplikasi | 0 | Tidak |
| `sistemparking_kel5/{device_sn}/event` | ESP32 → Aplikasi | 0 | Tidak |
| `sistemparking_kel5/{device_sn}/status` | ESP32 → Aplikasi | 0 | Ya |
| `sistemparking_kel5/{device_sn}/cmd` | Aplikasi → ESP32 | 1 | Tidak |

Subscribe aplikasi: `sistemparking_kel5/+/scan`, `sistemparking_kel5/+/enroll`, `sistemparking_kel5/+/event`, `sistemparking_kel5/+/status`

Subscribe ESP32: `sistemparking_kel5/{device_sn}/cmd`

## Field

| Field | Tipe | Keterangan |
|---|---|---|
| `gate_sn` | string | Serial number gate |
| `card_id` | string | UID kartu, hex huruf besar tanpa pemisah |
| `seq` | integer | Nomor urut scan per perangkat, `0` untuk buka manual |
| `req_id` | integer | `access_logs.log_id` |
| `action` | string | Perintah dari aplikasi |
| `event` | string | Kejadian dari ESP32 |
| `reason` | string | Alasan penolakan |
| `timeout` | integer | Detik |

## scan

ESP32 → Aplikasi

```json
{"gate_sn":"GATE-IN-01","card_id":"A1B2C3D4","seq":1532}
```

## cmd

Aplikasi → ESP32

### open

```json
{"gate_sn":"GATE-IN-01","action":"open","seq":1532,"req_id":17}
```

### open manual

```json
{"gate_sn":"GATE-IN-01","action":"open","seq":0,"req_id":19}
```

### deny

```json
{"gate_sn":"GATE-IN-01","action":"deny","seq":1533,"req_id":18,"reason":"EXPIRED"}
```

### enroll_start

```json
{"gate_sn":"GATE-IN-01","action":"enroll_start","timeout":30}
```

### enroll_cancel

```json
{"gate_sn":"GATE-IN-01","action":"enroll_cancel"}
```

### enroll_ok

```json
{"gate_sn":"GATE-IN-01","action":"enroll_ok"}
```

### enroll_fail

```json
{"gate_sn":"GATE-IN-01","action":"enroll_fail","reason":"ALREADY_REGISTERED"}
```

## event

ESP32 → Aplikasi

```json
{"gate_sn":"GATE-IN-01","event":"opened","req_id":17}
{"gate_sn":"GATE-IN-01","event":"passed","req_id":17}
{"gate_sn":"GATE-IN-01","event":"timeout","req_id":17}
{"gate_sn":"GATE-IN-01","event":"ignored","req_id":17}
{"gate_sn":"GATE-IN-01","event":"enroll_timeout"}
{"gate_sn":"GATE-IN-01","event":"enroll_busy"}
```

| Event | Arti | Aksi aplikasi |
|---|---|---|
| `opened` | Gate terbuka | `gate_status = 'OPENED'` |
| `passed` | Kendaraan lewat, gate tertutup | `gate_status = 'PASSED'`, isi `passed_at` |
| `timeout` | Tidak ada kendaraan, gate tertutup | `gate_status = 'TIMEOUT'`, batalkan sesi `transactions` |
| `ignored` | Perintah `open` terlambat diterima | `gate_status = 'TIMEOUT'`, batalkan sesi `transactions` |
| `enroll_timeout` | Mode daftar habis tanpa kartu | Tutup mode daftar |
| `enroll_busy` | Gate tidak IDLE | Tampilkan pesan gate sibuk |

## enroll

ESP32 → Aplikasi

```json
{"gate_sn":"GATE-IN-01","card_id":"A1B2C3D4"}
```

## status

ESP32 → Aplikasi, retained

### online

```json
{"state":"online","fw":"1.0.0","ip":"192.168.1.50","gates":["GATE-IN-01"]}
```

### offline (Last Will)

```json
{"state":"offline"}
```

### health (opsional, setiap 60 detik)

```json
{"state":"online","uptime":3600,"rssi":-58,"heap":182340,"gates":[{"gate_sn":"GATE-IN-01","state":"IDLE"}]}
```

## Nilai Enum

| Field | Nilai |
|---|---|
| `action` | `open`, `deny`, `enroll_start`, `enroll_cancel`, `enroll_ok`, `enroll_fail` |
| `event` | `opened`, `passed`, `timeout`, `ignored`, `enroll_timeout`, `enroll_busy` |
| `reason` (deny) | `NOT_REGISTERED`, `INACTIVE`, `EXPIRED`, `ALREADY_INSIDE`, `NOT_INSIDE` |
| `reason` (enroll_fail) | `ALREADY_REGISTERED`, `INVALID_CARD` |
| `state` (status) | `online`, `offline` |
| `state` (gate) | `IDLE`, `WAITING`, `OPEN`, `VEHICLE`, `CLOSING`, `ENROLL` |

## Parameter

| Parameter | Nilai |
|---|---|
| Keep-alive | 10 detik |
| Timeout menunggu `cmd` setelah scan | 3 detik |
| Timeout gate terbuka tanpa kendaraan | 15 detik |
| Timeout mode daftar | 30 detik |
| Debounce kartu yang sama | 3 detik |
| Interval reconnect ESP32 | 5 detik |
| Buffer PubSubClient | 512 byte |

## Aturan

1. ESP32 menjalankan `open` hanya jika `seq` sama dengan scan yang sedang ditunggu, atau `seq = 0` saat gate `IDLE`. Selain itu kirim event `ignored`.
2. `enroll_start` hanya diproses saat gate `IDLE`. Selain itu kirim event `enroll_busy`.
3. Mode daftar berakhir setelah satu kartu terbaca, `enroll_cancel`, atau timeout.
4. `gate_sn` yang tidak terdaftar atau `is_active = 0` diabaikan aplikasi.
5. `scanned_at` dan `passed_at` diisi aplikasi saat pesan diterima.
6. JSON tidak valid atau field wajib kosong diabaikan.
7. Gate ditutup oleh ESP32 secara lokal tanpa menunggu aplikasi.