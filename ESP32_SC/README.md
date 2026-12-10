# Firmware ESP32 Smart Parking

Panduan memasang firmware dan mengatur ESP32 melalui Serial Monitor.

Susunan kabel:
- 1 gate (1 RC522, 1 servo, 1 HC-SR04, lampu merah/hijau): [wiring_1_gate.txt](wiring_1_gate.txt)
- 2 gate dengan 1 ESP32: [wiring.txt](wiring.txt)

Lampu setiap gate mengikuti posisi palang: **merah** saat tertutup, **hijau** saat terbuka.

## 1. Library yang dibutuhkan

Pasang lewat **Arduino IDE → Tools → Manage Libraries**:

| Library | Pembuat |
|---|---|
| MFRC522 | GithubCommunity |
| PubSubClient | Nick O'Leary |
| ESP32Servo | Kevin Harrington |
| ArduinoJson (versi 7) | Benoit Blanchon |

`WiFi`, `SPI`, dan `Preferences` sudah termasuk dalam paket board ESP32.

## 2. Upload firmware

1. Pasang board ESP32 lewat **Boards Manager → esp32 by Espressif Systems**.
2. Pilih board **ESP32 Dev Module** dan port yang sesuai.
3. Buka `smartparking.ino`, lalu klik **Upload**.

> Jika ESP32 mendapat daya dari VIN, cabut sumber VIN sebelum mencolokkan USB untuk upload.

## 3. Membuka Serial Monitor

1. Buka **Tools → Serial Monitor**.
2. Atur baud rate ke **115200**.
3. Atur akhiran baris ke **Newline** atau **Both NL & CR**.
4. Tekan tombol **EN/RST** di ESP32. Konfigurasi saat ini dan daftar perintah akan tampil.

## 4. Daftar perintah

| Perintah | Fungsi |
|---|---|
| `help` | Menampilkan daftar perintah |
| `show` | Menampilkan konfigurasi serta status WiFi dan MQTT |
| `set <key> <value>` | Menyimpan satu pengaturan ke memori ESP32 |
| `reboot` | Menyalakan ulang ESP32 agar pengaturan baru dipakai |
| `factory_reset` | Menghapus semua pengaturan dan kembali ke bawaan |

Pengaturan tersimpan permanen dan tidak hilang saat ESP32 dimatikan. Setiap `set` yang berhasil membalas `OK, ketik 'reboot' untuk menerapkan`.

## 5. Daftar key

| Key | Isi | Bawaan |
|---|---|---|
| `wifi_ssid` | Nama WiFi (boleh mengandung spasi) | kosong |
| `wifi_pass` | Password WiFi | kosong |
| `mqtt_host` | Alamat broker MQTT | `192.168.1.10` |
| `mqtt_port` | Port broker MQTT | `1883` |
| `mqtt_user` | Username broker, kosongkan jika tidak ada | kosong |
| `mqtt_pass` | Password broker, kosongkan jika tidak ada | kosong |
| `device_sn` | Serial number ESP32, harus sama dengan **SN perangkat** di aplikasi | `ESP-01` |
| `gate1_sn` | Serial number gate 1, harus sama dengan **SN gate** di aplikasi | `GATE-IN-01` |
| `gate2_sn` | Serial number gate 2 | `GATE-OUT-01` |
| `gate1_enabled` | `1` = gate 1 dipakai, `0` = tidak | `1` |
| `gate2_enabled` | `1` = gate 2 dipakai, `0` = tidak | `0` |
| `gate1_dist` | Jarak (cm) di bawah nilai ini dianggap ada kendaraan di gate 1 | `50` |
| `gate2_dist` | Jarak (cm) untuk gate 2 | `50` |

## 6. Contoh pengaturan lengkap (2 gate, broker publik)

Ketik baris per baris, lalu tekan Enter di setiap baris:

```
set wifi_ssid NamaWifiKamu
set wifi_pass PasswordWifiKamu
set mqtt_host broker.mqtt.cool
set mqtt_port 1883
set device_sn ESP-7F3A9C
set gate1_sn GATE-IN-01
set gate2_sn GATE-OUT-01
set gate1_enabled 1
set gate2_enabled 1
set gate1_dist 50
set gate2_dist 50
reboot
```

Untuk **1 gate saja**, ganti baris gate 2 menjadi `set gate2_enabled 0` dan lewati `gate2_sn` serta `gate2_dist`.

Jika broker tidak memakai username dan password, `mqtt_user` dan `mqtt_pass` cukup dibiarkan kosong.

Untuk memakai broker internal aplikasi, isi `mqtt_host` dengan alamat IP laptop yang menjalankan aplikasi (misalnya `192.168.1.10`), lalu kosongkan **Host MQTT** di menu Pengaturan aplikasi.

## 7. Cek hasil

Setelah reboot, ketik `show`. Contoh hasil yang benar:

```
---- config ----
fw            : 1.0.0
wifi_ssid     : NamaWifiKamu
wifi_pass     : ****
mqtt_host     : broker.mqtt.cool
mqtt_port     : 1883
device_sn     : ESP-7F3A9C
gate1_sn      : GATE-IN-01
gate1_enabled : 1
gate2_sn      : GATE-OUT-01
gate2_enabled : 1
wifi          : 192.168.1.23
mqtt          : connected
----------------
```

Baris `wifi` harus berisi alamat IP dan `mqtt` harus `connected`. Di Dashboard aplikasi, perangkat `ESP-7F3A9C` akan tampil **online**.

## 8. Samakan dengan aplikasi

Di aplikasi, buka **Pengaturan → Gate** dan pastikan:

| Gate | SN gate | SN perangkat | Tipe | Aktif |
|---|---|---|---|---|
| Gate Masuk 1 | `GATE-IN-01` | `ESP-7F3A9C` | IN | ✓ |
| Gate Keluar 1 | `GATE-OUT-01` | `ESP-7F3A9C` | OUT | ✓ |

Jika SN gate atau SN perangkat tidak sama persis, scan kartu akan diabaikan oleh aplikasi.

## 9. Topic MQTT

Semua topic memakai awalan `sistemparking_kel5/{device_sn}/`:

| Arah | Topic |
|---|---|
| ESP32 → aplikasi | `sistemparking_kel5/ESP-7F3A9C/scan`, `/enroll`, `/event`, `/status` |
| Aplikasi → ESP32 | `sistemparking_kel5/ESP-7F3A9C/cmd` |

Format pesan lengkap ada di [mqtt_command.md](../mqtt_command.md).

## 10. Masalah umum

| Gejala | Penyebab dan solusi |
|---|---|
| `wifi : disconnected` | SSID atau password salah, atau WiFi 5 GHz. ESP32 hanya mendukung WiFi 2.4 GHz. |
| `mqtt : disconnected` | `mqtt_host`/`mqtt_port` salah, atau jaringan memblokir port 1883. |
| Scan kartu tidak masuk ke aplikasi | `device_sn` atau `gate1_sn`/`gate2_sn` tidak sama dengan pengaturan gate di aplikasi, atau gate di aplikasi belum aktif. |
| Muncul `Brownout detector was triggered` lalu restart | Daya kurang saat servo bergerak. Beri servo sumber 5V 2A terpisah dan satukan GND-nya. |
| RC522 tidak terdeteksi (versi `0x00` atau `0xFF`) | Cek kabel SPI dan pin SS/RST, serta pastikan RC522 diberi 3.3V. |
| `ERROR: key atau value tidak valid` | Nama key salah ketik, atau angka bernilai 0/kosong untuk `mqtt_port`/`gate1_dist`/`gate2_dist`. |
