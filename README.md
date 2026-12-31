# Picu

Task manager macOS pribadi: cepat, bisa dipakai penuh dari keyboard, dengan Notion sebagai database.
Semua perubahan disimpan di SQLite lokal dulu, lalu dikirim ke Notion di latar belakang.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/today-dark.png">
  <img src="docs/today-light.png" width="980" alt="Jendela Picu: sidebar berisi daftar, area, dan proyek, serta tugas hari ini dengan yang terlambat di atas">
</picture>

Semua data di gambar fiktif.

## Pemakaian

| Tombol | Fungsi |
| :--- | :--- |
| `⌃⌥Spasi` | Quick Add di atas aplikasi apa pun (ubah di Pengaturan) |
| `A` atau `⌘N` | Tambah tugas di jendela utama |
| `↑` `↓` atau `J` `K` | Berpindah |
| `X` | Selesai, atau buka lagi |
| `E` atau `Enter` | Edit judul, catatan, proyek, tugas induk, subtugas, status, prioritas, deadline, pengulangan, tag |
| `T` / `⇧T` | Jadwal ulang satu tugas / semua yang terlambat |
| `M` | Pindah proyek |
| `1` `2` `3` | Prioritas Tinggi, Sedang, Rendah |
| `/` atau `⌘F` | Cari |
| `⌘1` sampai `⌘6` | Buka Inbox, Hari ini, Mendatang, Menunggu, Semua, Selesai |
| `⌘7` dan `⌘8` | Semua area, semua proyek |
| `⌘9` | [Kuliah](#kuliah), jika dinyalakan |
| `C` | Ganti antara daftar, kanban (hanya di Hari ini), dan kalender |
| `←` `→` / `⇧←` `⇧→` | Di kanban: pindah kolom / geser tugas ke kolom sebelah |
| `⌘K` | Semua perintah |
| `⌘,` | Pengaturan: buka saat login, pintasan Quick Add, Kuliah, Google Calendar, Todoist |
| `⌘Z` | Urungkan |
| `⌘R` | Sinkronkan sekarang, sama dengan tombol panah melingkar di kanan atas |
| `⌘O` | Buka page di Notion |
| `⌘/` | Daftar semua pintasan, juga ada di menu Help |

Panduan singkatnya ada di menu Help, "Tutorial".

### Daftar, kanban, dan kalender

- Warna kotak centang menunjukkan prioritas: merah Tinggi, kuning Sedang, biru Rendah. Tanggal merah berarti terlambat,
  hijau berarti deadline-nya hari ini.
- Arahkan kursor ke tugas untuk tombol edit, jadwal ulang, pindah proyek, dan buka di Notion. Klik dua kali juga membuka
  form edit.
- Setiap daftar bisa disaring menurut prioritas, deadline, dan kategori (area, proyek, atau tag), lalu diurutkan.
  Filter kembali kosong saat pindah daftar.
- Hari ini bisa dilihat sebagai kanban menurut status: Backlog, In progress, Waiting for, dan Selesai. Geser tugas ke
  kolom lain untuk mengubah statusnya. Melepasnya di Selesai sama dengan mencentangnya, lalu tugas itu hilang dari papan.
- Kolom `Not started` hanya muncul jika ada tugas berstatus itu dari Notion, dan tidak bisa menjadi tujuan: tugas bertanggal
  selalu menjadi `Backlog`. `Delegate` dan `Decluter` diatur lewat form edit.
- `C` mengganti tampilan. Dari Hari ini dan Mendatang, kalender menampilkan semua tugas aktif yang
  bertanggal. Tombol "tanpa tanggal" membuka tugas yang tidak muncul di kisi.
- Tugas bisa punya rentang tanggal: isi "Sampai" di form edit, atau tanggal akhir di Notion. Tugas itu ada di Hari ini sejak
  hari pertama, dan baru terlambat setelah hari terakhir. `T` hanya menggeser hari pertamanya. Jika tanggal barunya
  sampai di hari terakhir atau sesudahnya, yang tersisa hanya tanggal baru itu. Rentang tidak punya jam.

<img src="docs/board.png" width="980" alt="Kanban Hari ini: kartu tugas di kolom Backlog, In progress, dan Waiting for, serta kolom Selesai untuk melepas tugas">

<img src="docs/calendar.png" width="980" alt="Tampilan kalender: tugas Desember dalam kisi bulan, yang terlambat berwarna merah lembut">

### Area dan proyek

Klik judul "Area" atau "Proyek" di sidebar untuk membuka halamannya. Panah di sebelahnya menutup daftarnya di sidebar.
Warna area sama di sidebar, di halaman Area, dan di baris tugas.

<img src="docs/areas.png" width="980" alt="Halaman Area: satu kartu berwarna per area, dengan jumlah tugas aktifnya">

Halaman Proyek mengelompokkan proyek menurut kategorinya di Notion. Progres adalah jumlah tugas yang sudah selesai dari
seluruh tugas proyek itu, termasuk yang berstatus `Delegate` dan `Decluter`.

<img src="docs/projects.png" width="980" alt="Halaman Proyek: proyek per kategori, dengan bilah progres dan deadline">

### Quick Add

Contoh: `Kirim nilai UTS besok jam 14 #akademik p1`, `Laporan tiap tanggal 5 @reporting`.
Kata yang dikenali disorot. Backspace tepat setelahnya mengembalikan kata itu ke judul.

<img src="docs/add-task.png" width="980" alt="Menulis tugas: besok, jam 14, #akademik, dan p1 disorot, dengan hasil bacaannya di bawah kolom">

- `jam 2` berarti 02.00; tulis `jam 2 siang` untuk 14.00.
- `senin depan` berarti Senin di minggu kalender berikutnya.

### Status koneksi

Notion punya baris sendiri di kiri bawah, begitu juga Kuliah, Todoist, dan Google Calendar jika dinyalakan di Pengaturan (`⌘,`).
Klik untuk melihat rinciannya. Panah di sebelah "Koneksi" melipat daftarnya. Yang Offline atau Gagal tetap tampil.

| Status | Artinya |
| :--- | :--- |
| Terhubung | Semua perubahan sudah terkirim |
| Menyinkronkan, atau "3 menunggu" | Sedang dikirim, atau masih antre |
| Offline | Tidak ada koneksi. Picu tetap bisa dipakai, perubahan dikirim nanti |
| Gagal | Ada yang perlu diperiksa. Alasannya ada di rincian |

### Tugas berulang

- Menyelesaikan tugas berulang membuat satu tugas baru dengan tanggal berikutnya, baik diselesaikan di Picu
  maupun di Notion. Yang lama tetap Done sebagai riwayat. Isi page (di bawah property) tidak ikut disalin.
- Tanggal berikutnya selalu setelah hari ini, jadi tugas yang lama terlambat tidak menumpuk.
- Rentang tanggal dipindahkan utuh ke tanggal berikutnya.
- Mengurungkan atau membuka lagi di Picu juga membatalkan tugas baru itu, kecuali sudah kamu ubah.
- Status `Delegate` dan `Decluter` menghentikan pengulangan. Mengosongkan "Berulang" di form edit juga.
- `tiap tanggal 31` jatuh di hari terakhir pada bulan yang lebih pendek.

### Subtugas

- Tambahkan dari form edit: tulis di kolom "Subtugas", lalu Enter. Tanggal, prioritas, dan tag dibaca seperti di Quick Add.
  Subtugas langsung tersimpan, juga jika form ditutup dengan Batal.
- Tugas yang sudah ada dijadikan subtugas lewat "Tugas induk" di form edit: ketik sebagian judul induknya, lalu Enter.
  Proyeknya mengikuti induk, dan bisa diganti sebelum disimpan. Kosongkan kolomnya untuk melepas.
- Subtugas adalah tugas biasa di Notion, terhubung lewat property relasi `Parent task`. Satu tingkat saja.
- Di Inbox, Menunggu, Semua, dan proyek, subtugas tampil di bawah induknya. Di daftar lain, nama induknya tertulis di baris.
- Menyelesaikan atau memindahkan induk di Picu ikut berlaku untuk subtugas yang masih aktif. `⌘Z` mengembalikan semuanya.
  Jika induk diselesaikan di Notion, subtugas tetap aktif.
- Tugas berulang berikutnya dibuat tanpa subtugas.

## Kuliah

Halaman untuk mencatat perkuliahan. Pertemuan dan mata kuliahnya berasal dari dua database Notion, Lecture Logs dan Course
Offerings. Fitur ini mati sejak awal. Untuk menyalakannya:

1. Beri connection Picu akses ke kedua database itu di Notion: menu `•••`, **Connections**.
2. Saat Picu tertutup, tambahkan data source ID keduanya ke `config.json`:

   ```json
   "lectures": { "logs": "ID_LECTURE_LOGS", "offerings": "ID_COURSE_OFFERINGS" }
   ```

3. Buka Picu, lalu nyalakan Kuliah di Pengaturan (`⌘,`), atau lewat `⌘K`, "Halaman Kuliah".

Selesai mengajar: `⌘9`, `X`, tulis catatan, `Enter`. Pertemuan yang baru selesai sudah terpilih saat halaman dibuka.

<img src="docs/lectures.png" width="980" alt="Halaman Kuliah: dua pertemuan yang belum dicatat di atas, lalu pertemuan pekan ini per hari dengan catatan dan label mata kuliah berwarna">

| Tombol | Fungsi |
| :--- | :--- |
| `↑` `↓` atau `J` `K` | Berpindah |
| `C` | Ganti tab: Pekan ini, Belum terlaksana, Mata kuliah |
| `←` `→` | Pekan sebelumnya atau berikutnya, di tab Pekan ini |
| `X` | Tandai `Terlaksana` dan buka kolom catatan. Pada yang sudah `Terlaksana`: kembali ke `Terjadwal`, catatannya tetap ada |
| `Enter` / `⇧Enter` di catatan | Simpan / baris baru |
| `Esc` di catatan | Tutup tanpa menyimpan catatan. Statusnya tetap `Terlaksana` |
| `E` atau `Enter` | Edit topik, catatan, status, dan mode |
| `G` | Buat tugas dari pertemuan. `Ada Tugas` tercentang setelah tugasnya tersimpan |
| `⌘O` | Buka page di Notion |
| `⌘Z` | Urungkan aksi terakhir, baik pada tugas maupun kuliah |

- Pekan ini: pertemuan per hari. "Belum dicatat" di atasnya memuat yang sudah lewat dan masih `Terjadwal`.
- Belum terlaksana: semua pertemuan berstatus `Terjadwal`, `Ditunda`, atau kosong dari pekan mana pun, juga yang tanpa tanggal.
- Mata kuliah: kartu untuk tiap mata kuliah yang `Status`-nya `Aktif` di Course Offerings.
- Judul pertemuan sama dengan judul page-nya di Notion. Mata kuliahnya menjadi label berwarna, seperti area pada tugas.
- Pada jam selesai muncul satu notifikasi. Klik untuk membuka pertemuannya. Pertemuan tanpa jam selesai, atau yang
  berlangsung beberapa hari, tidak diingatkan.
- Picu hanya mengubah status, topik, catatan, mode, dan `Ada Tugas`. `Done` mengikuti status. Membuat pertemuan, menghapusnya,
  dan mengganti tanggalnya dilakukan di Notion.
- Mengubah topik atau catatan dari Picu menghapus format teksnya di Notion, misalnya huruf tebal dan tautan.
- Jika catatan yang sama diubah di Notion dan di Picu, yang dari Picu dipakai. Teks yang tertimpa ada di rincian status.
- Perubahan di Notion muncul paling lama 5 menit saat jendela terlihat, atau 15 menit di latar belakang.

Saat dimatikan, catatan yang belum terkirim tetap tersimpan di Mac ini dan dikirim setelah fitur dinyalakan lagi. Gangguan
pada Kuliah tidak memengaruhi sinkronisasi tugas.

## Todoist

Picu bisa menampilkan tugas Hari ini di satu project Todoist, misalnya supaya bisa dicentang dari HP. Fitur ini mati
sejak awal. Untuk menyalakannya:

1. Ambil token API di <https://app.todoist.com/app/settings/integrations>. Simpan dengan perintah di bagian
   [Token](#token).
2. Pastikan masih ada kuota project. Akun gratis dibatasi 5, dan Picu membuat satu project bernama "Picu".
   Jika project dengan nama itu sudah ada, Picu memakainya.
3. Nyalakan Todoist di Pengaturan (`⌘,`), atau lewat `⌘K`, "Kirim Hari ini ke Todoist".

Dari Picu ke Todoist:

- Yang dikirim adalah isi Hari ini, termasuk yang terlambat: judul, catatan, deadline, dan prioritas.
  Subtugas dan tugas berulang tampil sebagai tugas biasa.
- Tugas yang selesai di Picu ikut selesai di Todoist. Tugas yang keluar dari Hari ini dihapus dari sana.
- Item yang kamu beri subtugas di Todoist tidak dihapus atau diselesaikan, karena subtugas itu akan ikut terkena.
  Alasannya tampil di status.

Dari Todoist ke Picu:

- Hanya centang yang dibaca, paling lama 1 menit kemudian selama Picu berjalan. Tugas selesai di Picu, lalu di Notion.
- Perubahan judul, tanggal, atau prioritas di Todoist diabaikan, begitu juga tugas yang dibuat langsung di sana.
- Menghapus item di Todoist tidak menyelesaikan tugasnya. Item itu baru dikirim lagi besok, jika masih masuk Hari ini.

Saat dimatikan, item yang sudah ada di Todoist dibiarkan. Gangguan Todoist tidak memengaruhi sinkronisasi Notion;
statusnya punya baris sendiri di kiri bawah.

Nama project bisa diganti di `config.json` saat Picu tertutup:

```json
"todoist": { "project": "Picu", "enabled": true }
```

## Calendar

Picu bisa menulis semua tugas bertanggal ke satu kalender di aplikasi Calendar. macOS meneruskannya ke akun kalender itu,
jadi tugas tampil juga di iPhone dan iPad. Fitur ini mati sejak awal. Untuk menyalakannya:

1. Buat kalender baru bernama "Picu", misalnya di Google Calendar. Jangan dibagikan: judul tugas akan terbaca di sana.
2. Pastikan kalender itu tampil di aplikasi Calendar di Mac. Jika belum, aktifkan akunnya di System Settings > Internet
   Accounts.
3. Nyalakan Google Calendar di Pengaturan (`⌘,`), atau lewat `⌘K`, "Kirim tugas ke Calendar". Pilih **Allow Full
   Access** saat macOS bertanya.

Yang tampil:

- Tugas tanpa jam menjadi acara seharian. Tugas berjam menjadi blok sesuai durasinya, atau 30 menit jika tidak ada jam selesai.
- Tugas yang selesai diberi awalan ☁️ dan tetap di tanggalnya. Tugas yang sudah selesai sebelum punya acara tidak ditulis.
- Tugas berulang hanya tampil untuk kejadian berikutnya.
- Acara baru dibuat untuk tugas dari 1 tahun lalu sampai 2 tahun ke depan.

Arahnya hanya dari Picu ke Calendar:

- Mengganti judul, menggeser, atau menghapus acara tidak mengubah tugas. Picu mengembalikannya, paling lama 15 menit setelah
  perubahan itu sampai di Mac.
- Acara lain, juga yang kamu buat sendiri di kalender "Picu", tidak disentuh. Picu mengenali acaranya dari baris
  `picu-id` di catatan acara, jadi jangan hapus baris itu.
- Mac harus menyala dan Picu berjalan. Status "Terhubung" berarti sudah tertulis di Mac ini, bukan sudah sampai di iPhone.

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
| Database lokal Kuliah, jika dinyalakan | `~/Library/Application Support/id.picu.desktop/lectures.db` |
| ID database Notion, pintasan, project Todoist, dan nama kalender | `~/Library/Application Support/id.picu.desktop/config.json` |
| Cadangan Notion sebelum Picu mulai menulis (JSON) | `~/Library/Application Support/id.picu.desktop/backup/` |
| Data database uji | `~/Library/Application Support/id.picu.desktop/uji/` |
| Token Notion | Keychain login, item `picu-notion` |
| Token Todoist | Keychain login, item `picu-todoist` |
| Buka saat login | `~/Library/LaunchAgents/id.picu.desktop.login.plist` |

Menghapus `picu.db` (beserta `picu.db-wal` dan `picu.db-shm`, saat Picu tertutup) aman hanya jika status Notion di kiri bawah "Terhubung": semua tugas ditarik ulang dari Notion.
Perubahan yang masih "menunggu" hanya ada di berkas itu. Hal yang sama berlaku untuk `lectures.db` dan status Kuliah.

Catatan tentang item mana milik tugas mana di Todoist juga hanya ada di sana. Jika `picu.db` dihapus, atau diganti
cadangan lama, item di Todoist bisa ganda. Hapus dulu isi project "Picu" di Todoist sebelum menyalakannya lagi.

Membuat cadangan baru semua database (hanya membaca Notion; isi page di bawah property tidak ikut):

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

## Menambah tugas dari iPhone

Aplikasi Shortcuts bisa mengirim tugas langsung ke Notion. Picu menariknya paling lama 5 menit kemudian, atau
begitu jendelanya dibuka.

**Risiko:** token tersimpan sebagai teks biasa di dalam shortcut. Siapa pun yang bisa membuka shortcut itu, atau
menerima salinannya, bisa membaca dan mengubah semua yang boleh diakses token. Karena itu:

- Buat connection Notion **terpisah** untuk iPhone, jangan pakai token Picu. Beri kemampuan *Insert content* saja,
  dan akses ke Task Tracker saja. Jika iPhone hilang, cabut connection itu tanpa mengganggu Picu.
- Jangan membagikan shortcut-nya, juga lewat tautan iCloud.

Langkahnya di Shortcuts:

1. **Ask for Input**, tipe Text, pertanyaan "Tugas baru".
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
Shortcuts. Tugas masuk ke Inbox dengan status Not started; teksnya tidak dibaca parser Picu.

## Jika ada masalah

Klik baris [status](#status-koneksi) di kiri bawah untuk melihat alasan kegagalan, mencoba lagi, dan membaca catatan
konflik (nilai Notion yang tertimpa perubahanmu).

Jika project di Todoist dihapus atau diarsipkan, kiriman ke sana berhenti sampai kamu memilih "Coba lagi". Picu lalu
memakai project dengan nama itu jika ada, atau membuatnya lagi.

Jika izin Calendar pernah ditolak, pilih Full Access untuk Picu di System Settings > Privacy & Security > Calendars, lalu
buka Picu lagi.

Catatan untuk pengembangan ada di `CLAUDE.md`.

## Lisensi

[MIT](LICENSE)
