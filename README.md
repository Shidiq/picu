# Picu

Task manager macOS pribadi: cepat, bisa dipakai penuh dari keyboard, dengan Notion sebagai database.
Semua perubahan disimpan di SQLite lokal dulu, lalu dikirim ke Notion di latar belakang.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/today-dark.png">
  <img src="docs/today-light.png" width="980" alt="Jendela Picu: sidebar berisi daftar, area, dan proyek, serta task hari ini dengan yang terlambat di atas">
</picture>

Semua data di gambar fiktif.

## Pemakaian

| Tombol | Fungsi |
| :--- | :--- |
| `⌃⌥Spasi` | Quick Add di atas aplikasi apa pun (ubah di Pengaturan) |
| `A` | Tambah task di jendela utama |
| `↑` `↓` atau `J` `K` | Berpindah |
| `X` | Selesai, atau buka lagi |
| `E` atau `Enter` | Edit judul, catatan, proyek, task induk, sub task, status, prioritas, tenggat, pengulangan, tag |
| `T` / `⇧T` | Jadwal ulang satu task / semua yang terlambat |
| `M` | Pindah proyek |
| `1` `2` `3` | Prioritas Tinggi, Sedang, Rendah |
| `/` | Cari |
| `⌘K` | Semua perintah |
| `⌘,` | Pengaturan: buka saat login, pintasan Quick Add, Calendar, Todoist |
| `⌘Z` | Urungkan |
| `⌘O` | Buka page di Notion |
| `⌘/` | Daftar semua pintasan, juga ada di menu Help |

Panduan singkatnya ada di menu Help, "Tutorial".

Contoh Quick Add: `Kirim nilai UTS besok jam 14 #akademik p1`, `Laporan tiap tanggal 5 @reporting`.
Kata yang dikenali disorot. Backspace tepat setelahnya mengembalikan kata itu ke judul.

<img src="docs/add-task.png" width="980" alt="Menulis task: besok, jam 14, #akademik, dan p1 disorot, dengan hasil bacaannya di bawah kolom">

- `jam 2` berarti 02.00; tulis `jam 2 siang` untuk 14.00.
- `senin depan` berarti Senin di minggu kalender berikutnya.

### Task berulang

- Menyelesaikan task berulang membuat satu task baru dengan tanggal berikutnya, baik diselesaikan di Picu
  maupun di Notion. Yang lama tetap Done sebagai riwayat. Isi page (di bawah property) tidak ikut disalin.
- Tanggal berikutnya selalu setelah hari ini, jadi task yang lama terlambat tidak menumpuk.
- Mengurungkan atau membuka lagi di Picu juga membatalkan task baru itu, kecuali sudah kamu ubah.
- Status `Delegate` dan `Decluter` menghentikan pengulangan. Mengosongkan "Berulang" di form edit juga.
- `tiap tanggal 31` jatuh di hari terakhir pada bulan yang lebih pendek.

### Sub task

- Tambahkan dari form edit: tulis di kolom "Sub task", lalu Enter. Tanggal, prioritas, dan tag dibaca seperti di Quick Add.
  Sub task langsung tersimpan, juga jika form ditutup dengan Batal.
- Task yang sudah ada dijadikan sub task lewat "Task induk" di form edit: ketik sebagian judul induknya, lalu Enter.
  Proyeknya mengikuti induk, dan bisa diganti sebelum disimpan. Kosongkan kolomnya untuk melepas.
- Sub task adalah task biasa di Notion, terhubung lewat property relasi `Parent task`. Satu tingkat saja.
- Di Inbox, Menunggu, Semua, dan proyek, sub task tampil di bawah induknya. Di daftar lain, nama induknya tertulis di baris.
- Menyelesaikan atau memindahkan induk di Picu ikut berlaku untuk sub task yang masih aktif. `⌘Z` mengembalikan semuanya.
  Jika induk diselesaikan di Notion, sub task tetap aktif.
- Task berulang berikutnya dibuat tanpa sub task.

## Todoist

Picu bisa menampilkan task Hari ini di satu project Todoist, misalnya supaya bisa dicentang dari HP. Fitur ini mati
sejak awal. Untuk menyalakannya:

1. Ambil token API di <https://app.todoist.com/app/settings/integrations>. Simpan dengan perintah di bagian
   [Token](#token).
2. Pastikan masih ada kuota project. Akun gratis dibatasi 5, dan Picu membuat satu project bernama "Picu".
   Jika project dengan nama itu sudah ada, Picu memakainya.
3. Nyalakan Todoist di Pengaturan (`⌘,`), atau lewat `⌘K`, "Kirim Hari ini ke Todoist".

Dari Picu ke Todoist:

- Yang dikirim adalah isi Hari ini, termasuk yang terlambat: judul, catatan, tenggat, dan prioritas.
  Sub task dan task berulang tampil sebagai task biasa.
- Task yang selesai di Picu ikut selesai di Todoist. Task yang keluar dari Hari ini dihapus dari sana.
- Item yang kamu beri sub task di Todoist tidak dihapus atau diselesaikan, karena sub task itu akan ikut terkena.
  Alasannya tampil di status.

Dari Todoist ke Picu:

- Hanya centang yang dibaca, paling lama 1 menit kemudian selama Picu berjalan. Task selesai di Picu, lalu di Notion.
- Perubahan judul, tanggal, atau prioritas di Todoist diabaikan, begitu juga task yang dibuat langsung di sana.
- Menghapus item di Todoist tidak menyelesaikan task-nya. Item itu baru dikirim lagi besok, jika masih masuk Hari ini.

Saat dimatikan, item yang sudah ada di Todoist dibiarkan. Gangguan Todoist tidak memengaruhi sinkronisasi Notion;
statusnya punya baris sendiri di kiri bawah.

Nama project bisa diganti di `config.json` saat Picu tertutup:

```json
"todoist": { "project": "Picu", "enabled": true }
```

## Calendar

Picu bisa menulis semua task bertanggal ke satu kalender di aplikasi Calendar. macOS meneruskannya ke akun kalender itu,
jadi task tampil juga di iPhone dan iPad. Fitur ini mati sejak awal. Untuk menyalakannya:

1. Buat kalender baru bernama "Picu", misalnya di Google Calendar. Jangan dibagikan: judul task akan terbaca di sana.
2. Pastikan kalender itu tampil di aplikasi Calendar di Mac. Jika belum, aktifkan akunnya di System Settings > Internet
   Accounts.
3. Nyalakan Calendar di Pengaturan (`⌘,`), atau lewat `⌘K`, "Kirim task ke Calendar". Pilih **Allow Full Access** saat
   macOS bertanya.

Yang tampil:

- Task tanpa jam menjadi acara seharian. Task berjam menjadi blok sesuai durasinya, atau 30 menit jika tidak ada jam selesai.
- Task yang selesai diberi awalan ☁️ dan tetap di tanggalnya. Task yang sudah selesai sebelum punya acara tidak ditulis.
- Task berulang hanya tampil untuk kejadian berikutnya.
- Acara baru dibuat untuk task dari 1 tahun lalu sampai 2 tahun ke depan.

Arahnya hanya dari Picu ke Calendar:

- Mengganti judul, menggeser, atau menghapus acara tidak mengubah task. Picu mengembalikannya, paling lama 15 menit setelah
  perubahan itu sampai di Mac.
- Acara lain, juga yang kamu buat sendiri di kalender "Picu", tidak disentuh. Picu mengenali acaranya dari baris
  `picu-id` di catatan acara, jadi jangan hapus baris itu.
- Mac harus menyala dan Picu berjalan. Status "Tersinkron" berarti sudah tertulis di Mac ini, bukan sudah sampai di iPhone.

Saat dimatikan, acara yang sudah ada dibiarkan. Nama kalender bisa diganti di `config.json` saat Picu tertutup:

```json
"calendar": { "name": "Picu", "enabled": true }
```

## Memasang dan memperbarui

Butuh Xcode Command Line Tools, Rust 1.90 atau lebih baru, dan Node dengan Corepack.

Sekali saja di setiap Mac, buat identitas tanda tangan lokal:

```bash
dev/signing.sh
```

Build pertama setelahnya meminta izin memakai kunci itu. Pilih **Always Allow**.

Pasang, atau perbarui setelah kode berubah:

```bash
dev/install.sh
```

Skrip ini membangun aplikasi, menutup Picu, mengganti `/Applications/Picu.app`, lalu membukanya lagi.
Data tidak tersentuh, tetapi versi baru bisa memperbarui susunan `picu.db`, dan setelah itu versi lama tidak bisa
membukanya. Versi dengan fitur Todoist termasuk yang begitu. Cadangkan dulu saat Picu tertutup dan statusnya
"Tersinkron":

```bash
cp -Rp ~/Library/Application\ Support/id.picu.desktop ~/Desktop/picu-cadangan
```

Buka otomatis saat login: Pengaturan (`⌘,`), "Buka Picu saat login". Picu akan mulai di menu bar tanpa jendela.

## Lokasi data

| Apa | Di mana |
| :--- | :--- |
| Database lokal | `~/Library/Application Support/id.picu.desktop/picu.db` |
| ID database Notion, pintasan, project Todoist, dan nama kalender | `~/Library/Application Support/id.picu.desktop/config.json` |
| Cadangan Notion sebelum Picu mulai menulis (JSON) | `~/Library/Application Support/id.picu.desktop/backup/` |
| Data database uji | `~/Library/Application Support/id.picu.desktop/uji/` |
| Token Notion | Keychain login, item `picu-notion` |
| Token Todoist | Keychain login, item `picu-todoist` |
| Buka saat login | `~/Library/LaunchAgents/id.picu.desktop.login.plist` |

Menghapus `picu.db` (beserta `picu.db-wal` dan `picu.db-shm`, saat Picu tertutup) aman hanya jika status di kiri bawah "Tersinkron": semua task ditarik ulang dari Notion.
Perubahan yang masih "menunggu" hanya ada di berkas itu.

Catatan tentang item mana milik task mana di Todoist juga hanya ada di sana. Jika `picu.db` dihapus, atau diganti
cadangan lama, item di Todoist bisa ganda. Hapus dulu isi project "Picu" di Todoist sebelum menyalakannya lagi.

Membuat cadangan baru kedua database (hanya membaca Notion; isi page di bawah property tidak ikut):

```bash
python3 dev/production.py backup
```

Memeriksa apakah Picu membaca Notion dengan benar:

```bash
python3 dev/production.py compare
```

## Token

Simpan atau ganti token. Perintah ini meminta token tanpa menampilkannya:

```bash
security add-generic-password -U -s picu-notion -a notion -w
```

Untuk Todoist:

```bash
security add-generic-password -U -s picu-todoist -a todoist -w
```

Lalu tutup dan buka lagi Picu.

Mencabut token Notion:

1. Buka <https://www.notion.so/profile/integrations>, pilih connection Picu, lalu ganti (refresh) atau hapus
   secret-nya. Token lama langsung tidak berlaku.
2. Hapus salinannya dari Mac:

```bash
security delete-generic-password -s picu-notion -a notion
```

Token Todoist dikelola di <https://app.todoist.com/app/settings/integrations>. Token itu membuka seluruh akun Todoist, bukan hanya
project "Picu". Hapus salinannya dari Mac:

```bash
security delete-generic-password -s picu-todoist -a todoist
```

Batas keamanannya: Picu membaca token lewat program `security` bawaan macOS, sehingga program lain yang berjalan
sebagai pengguna Mac ini juga bisa memintanya. Item yang hanya bisa dibaca Picu butuh sertifikat Apple Developer;
tanpa itu, macOS menanyakan izin ulang setelah setiap build.

## Menambah task dari iPhone

Aplikasi Shortcuts bisa mengirim task langsung ke Notion. Picu menariknya paling lama 5 menit kemudian, atau
begitu jendelanya dibuka.

**Risiko:** token tersimpan sebagai teks biasa di dalam shortcut. Siapa pun yang bisa membuka shortcut itu, atau
menerima salinannya, bisa membaca dan mengubah semua yang boleh diakses token. Karena itu:

- Buat connection Notion **terpisah** untuk iPhone, jangan pakai token Picu. Beri kemampuan *Insert content* saja,
  dan akses ke Task Tracker saja. Jika iPhone hilang, cabut connection itu tanpa mengganggu Picu.
- Jangan membagikan shortcut-nya, juga lewat tautan iCloud.

Langkahnya di Shortcuts:

1. **Ask for Input**, tipe Text, pertanyaan "Task baru".
2. **Get Contents of URL** dengan URL `https://api.notion.com/v1/pages`, Method **POST**.
3. Headers: `Authorization` = `Bearer TOKEN_IPHONE`, `Notion-Version` = `2026-12-01`.
4. Request Body **File**, isinya aksi **Text** berikut. Ganti `ID_TASK_TRACKER` dengan data source ID (nilai `tasks` di
   `config.json`), dan
   `INPUT` dengan variabel dari langkah 1:

```json
{
  "parent": { "type": "data_source_id", "data_source_id": "ID_TASK_TRACKER" },
  "properties": { "Nama Task": { "title": [{ "text": { "content": "INPUT" } }] } }
}
```

5. Tambahkan header `Content-Type` = `application/json`.

Judul yang memuat tanda kutip ganda akan merusak JSON ini. Hindari, atau susun body lewat pilihan **JSON** di
Shortcuts. Task masuk ke Inbox dengan status Not started; teksnya tidak dibaca parser Picu.

## Jika ada masalah

Status sinkronisasi ada di kiri bawah jendela, satu baris untuk Notion, dan masing-masing satu untuk Todoist
dan Calendar jika aktif. Klik untuk melihat alasan kegagalan, mencoba lagi, dan membaca catatan konflik (nilai Notion yang tertimpa perubahanmu).

Jika project di Todoist dihapus atau diarsipkan, kiriman ke sana berhenti sampai kamu memilih "Coba lagi". Picu lalu
memakai project dengan nama itu jika ada, atau membuatnya lagi.

Jika izin Calendar pernah ditolak, pilih Full Access untuk Picu di System Settings > Privacy & Security > Calendars, lalu
buka Picu lagi.

Catatan untuk pengembangan ada di `CLAUDE.md`.

## Lisensi

[MIT](LICENSE)
