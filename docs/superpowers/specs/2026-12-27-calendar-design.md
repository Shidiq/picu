# Rancangan: task Picu langsung ke Calendar

Tanggal: 27 Desember 2026. Status: disetujui 27 Desember 2026.

## Tujuan

Semua task aktif yang bertanggal tampil di aplikasi Calendar di Mac, iPhone dan iPad, berdampingan dengan agenda lain.
Jalur ini tidak bergantung pada Todoist maupun Claude.

Berhasil jika:

- task yang dibuat atau diubah di Picu tertulis di Calendar Mac dalam 5 detik;
- perubahan dari Notion ikut tertulis setelah Picu menariknya, tanpa membuka jendela Picu;
- tidak ada acara dobel atau hilang setelah offline, force quit, atau build ulang;
- kalender lain tidak pernah berubah.

## Keputusan

| Hal | Pilihan | Alasan |
|---|---|---|
| Jalur | EventKit, lalu macOS menyinkronkan ke Google | Tanpa token baru. Antrean offline ditangani macOS |
| Arah | Satu arah, Picu ke Calendar | Notion tetap satu-satunya sumber data |
| Tempat | Satu kalender khusus bernama `Picu` | Kalender lain aman, dan mudah disembunyikan |
| Tanda selesai | `☁️` di depan judul | Permintaan pengguna, menggantikan `✓` |
| Catatan status | Tidak ada tabel baru | Kalender lokal bisa dibaca langsung setiap putaran |

Google Calendar API langsung tidak dipilih: perlu OAuth, token kedua, dan antrean offline sendiri, padahal Mac tetap
harus menyala.

## Yang terlihat di Calendar

| Task | Acara |
|---|---|
| Tanggal saja | Seharian, status bebas |
| Rentang tanggal | Seharian, hari terakhir ikut dihitung |
| Tanggal dan jam | Blok 30 menit, status sibuk |
| Jam mulai dan selesai | Blok sesuai durasinya |
| Terlambat | Tetap di tanggal aslinya |
| Selesai | Tetap di tempatnya, judul menjadi `☁️ Judul` |
| Dibuka lagi | `☁️` hilang |
| Tanggal dihapus, atau task dihapus | Acara dihapus |
| Berulang | Hanya kejadian berikutnya, karena itulah task yang ada di Picu |
| Sub task bertanggal | Acara sendiri |

- Task yang sudah selesai sebelum punya acara tidak dibuatkan acara. Riwayat lama tidak membanjiri kalender.
- Catatan acara hanya berisi tautan Notion dan baris `picu-id: <ID task>`. Isi catatan task tidak disalin.
- Picu tidak memasang alarm pada acara. Notifikasi Picu di Mac tetap seperti sekarang.
- Menggeser, mengubah judul, atau menghapus acara di Calendar tidak mengubah task. Picu mengembalikannya pada putaran
  berikutnya, paling lambat 15 menit setelah perubahan itu sampai di Mac.

## Cara kerja

Satu putaran:

1. Cari kalender yang namanya sama persis dengan pengaturan. Harus tepat satu, dan bisa ditulisi.
2. Baca acara di kalender itu, dari 1 tahun lalu sampai 2 tahun ke depan. EventKit membatasi pencarian sampai 4 tahun.
3. Baca task dari SQLite, lalu susun acara yang seharusnya ada. Acara baru hanya dibuat dalam rentang yang sedikit lebih
   sempit dari yang dibaca, supaya selalu ditemukan lagi.
4. Bandingkan. Buat, ubah, atau hapus hanya yang berbeda.

`picu-id` di dalam acara menjadi satu-satunya penghubung. ID acara dari EventKit tidak dipakai, karena bisa berubah
setelah sinkronisasi. Acara dan `picu-id` disimpan sekaligus, jadi force quit di tengah putaran tidak menghasilkan
dobel: putaran berikutnya menemukan acara itu dan melanjutkan.

Yang dibandingkan: judul, mulai, selesai, seharian atau tidak, dan apakah catatan memuat tautan serta
`picu-id`. Status bebas atau sibuk ditulis tetapi tidak dibandingkan, karena tidak semua kalender menyimpannya. Isi catatan tidak dibandingkan huruf demi huruf, karena Google dapat mengubah formatnya dan memicu
penulisan tanpa henti.

Putaran berjalan saat Picu mulai, 2 detik setelah perubahan pertama, saat hari berganti, dan setiap 15 menit.

### Aturan pengaman

- Acara tanpa `picu-id` tidak pernah diubah atau dihapus.
- Jika SQLite atau kalender gagal dibaca, putaran berhenti sebelum menulis apa pun.
- Jika dua acara memuat `picu-id` yang sama, satu disimpan dan sisanya dihapus.
- Kalender tidak pernah dibuat otomatis. Pengguna membuatnya sekali di Google Calendar.
- Dengan `PICU_DIR`, nama bawaannya `Picu Uji`, supaya percobaan tidak menyentuh kalender produksi.
- Satu penulis per folder data, dengan kunci `picu.calendar.lock`.

## Perubahan kode

| Berkas | Isi |
|---|---|
| `crates/picu-core/src/calendar.rs` (baru) | Task menjadi acara, dan selisih antara yang ada dan yang seharusnya. Tanpa EventKit, jadi mudah diuji |
| `crates/picu-core/src/store.rs` | `visible` dibuka untuk modul lain di crate ini. `task` tidak cukup, karena ikut mengembalikan task tersembunyi |
| `src-tauri/src/calendar.rs` (baru) | Izin, thread sendiri, baca dan tulis lewat EventKit, sakelar, status |
| `src-tauri/src/config.rs`, `todoist.rs` | Pembacaan blok pengaturan dipakai bersama |
| `src-tauri/src/main.rs` | `refresh` memberi tahu thread kalender. Fungsi ini sudah dipanggil pada setiap perubahan |
| `src-tauri/Info.plist` (baru) | `NSCalendarsFullAccessUsageDescription` |
| `src-tauri/Entitlements.plist` (baru) dan `tauri.conf.json` | `com.apple.security.personal-information.calendars` |
| `src-tauri/Cargo.toml` | `objc2-event-kit` 0.3, satu keluarga dengan `objc2` yang sudah dipakai |
| `backend.ts`, `App.svelte`, `Details.svelte` | Perintah "Kirim task ke Calendar", baris status, dan penjelasan galat |
| `CLAUDE.md`, `README.md` | Aturan dan cara pakai |

Pengaturan disimpan di `config.json` sebagai `"calendar": { "name": "Picu", "enabled": true }`. Fitur mati selama blok ini
belum ada. Tidak ada migrasi `picu.db`.

Thread kalender membuka koneksi SQLite sendiri, seperti mirror Todoist. UI tidak pernah menunggu EventKit.

## Galat

| Keadaan | Yang terjadi |
|---|---|
| Izin ditolak | Status gagal, dengan petunjuk ke System Settings > Privacy & Security > Calendars |
| Kalender tidak ada, atau ada dua | Status gagal dengan nama yang dicari. Tidak ada yang ditulis |
| Satu acara gagal disimpan | Acara lain tetap jalan, jumlah yang gagal tampil, dicoba lagi pada putaran berikutnya |
| Mac offline | Acara tersimpan di Mac, macOS mengirimnya nanti |
| Fitur dimatikan | Acara yang sudah ada dibiarkan |

Status "sinkron" berarti sudah tertulis di Calendar Mac. Picu tidak bisa memastikan Google sudah menerimanya, dan teks di
UI mengatakan itu apa adanya.

## Tahapan

**0. Pembuktian.** Dikerjakan 27 Desember 2026 di kalender `Picu Uji`, dengan aplikasi uji terpisah.

- Lolos: akun Google kerja aktif di Calendar Mac, dan `Picu Uji` bisa ditulisi.
- Lolos: izin bertahan pada tiga build dengan kode berbeda.
- Lolos: `picu-id`, `☁️`, jam, dan acara seharian utuh di Google dan saat dibaca lagi di Mac.
- Temuan: acara seharian harus berakhir pukul 23.59.59. Tengah malam di hari terakhir membuat hari itu hilang.
- Lolos: acara tampil di iPhone dan iPad, dicek oleh pengguna.

**1. Inti dan tes.** `picu-core::calendar` dengan tabel tes: setiap baris di "Yang terlihat di Calendar", task
tersembunyi, acara dobel, acara tanpa `picu-id`, dan putaran kedua yang kosong.

**2. Aplikasi.** Thread, sakelar, status. Uji pada data `uji`: offline, force quit, izin dicabut, kalender diganti nama.
Percobaan memakai `Picu.app` yang dijalankan dengan `open --env PICU_DIR=…`, supaya izin kalender diminta atas nama Picu,
bukan Terminal.

**3. Produksi.** Setelah disetujui: pengguna membuat kalender `Picu`, lalu fitur dinyalakan. Selama masa uji 3 hari,
kalender `Notion` dan `Todoist` disembunyikan agar tidak tampak dobel.

**4. Peralihan.** Pengguna menghentikan jadwal Claude yang mengisi kalender `Notion`, lalu mirror Todoist dimatikan.
Kodenya tetap ada. Menghapus kalender lama adalah keputusan terpisah.

## Batasan

- Mac harus menyala dan Picu berjalan. Saat Mac tidur, perubahan dari Notion menunggu.
- Setelah mirror Todoist mati, task tidak bisa dicentang dari aplikasi Todoist. Di iPhone, centang lewat Notion.
- Picu tidak bisa mengatur privasi acara lewat EventKit. Kalender `Picu` jangan dibagikan, karena judul task bisa memuat
  nama orang.
- Acara yang lebih tua dari 1 tahun tidak lagi diperbarui. Jika task selama itu dijadwalkan ulang, acara lamanya
  tertinggal.

## Tidak termasuk

Dua arah (geser acara untuk memindahkan task), alarm di acara, warna per proyek, pilihan proyek yang dikirim, dan Google
Calendar API.
