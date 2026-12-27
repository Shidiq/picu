# Bangun "Picu": task manager desktop cepat dengan Notion sebagai database

Kamu membangun aplikasi macOS pribadi untuk satu pengguna. Rasanya harus seperti Todoist (cepat, sederhana, bisa dipakai penuh dari keyboard), tetapi semua task tersimpan di database Notion yang sudah ada. "Picu" adalah nama kerja dan boleh diganti.

Masalah yang diselesaikan: task sekarang terbagi antara Todoist dan Notion, sehingga saya harus berpindah aplikasi. Setelah aplikasi ini stabil, Todoist berhenti dipakai.

Berkomunikasilah dengan saya dalam Bahasa Indonesia. Kode, nama variabel, commit, dan komentar dalam bahasa Inggris.

## Prinsip yang tidak boleh dilanggar

1. **UI tidak pernah menunggu jaringan.** Semua baca dan tulis dari UI menuju SQLite lokal. Sinkronisasi ke Notion berjalan di latar belakang.
2. **Task tidak boleh hilang atau dobel**, termasuk saat offline, aplikasi ditutup paksa, atau Notion mengembalikan error.
3. **Database produksi tidak disentuh selama pengembangan.** Gunakan database uji. Menulis ke produksi baru boleh setelah saya menyetujuinya di Fase 5.
4. **Jangan menghapus page atau mengubah schema di Notion produksi tanpa persetujuan saya.**
5. **Token hanya disimpan di macOS Keychain.** Jangan ditulis ke file, log, argumen perintah, atau git, dan jangan minta saya menempelkannya di chat ini.

## Lingkungan

- MacBook Pro M5, RAM 24 GB, shell **fish** (perintah untuk saya harus valid di fish), terminal Ghostty.
- Zona waktu mengikuti sistem, biasanya Asia/Jakarta.
- Periksa dulu apa yang sudah terpasang (Xcode Command Line Tools, Rust, Node, pnpm). Tanyakan sebelum memasang sesuatu secara global.

## Stack

- **Tauri 2**: core di Rust, UI di WKWebView bawaan macOS.
- **Svelte 5 + TypeScript + Vite**, tanpa component library besar.
- **SQLite** mode WAL lewat `rusqlite`; `reqwest` + `tokio` untuk jaringan; `keyring` untuk Keychain.
- Semua logika (sync, parser, recurrence, query) berada di crate Rust terpisah `picu-core` yang tidak bergantung pada Tauri. UI hanya memanggil command dan menerima event.

Alasannya: input teks, IME, dan aksesibilitas matang di WebView, dan core yang sama dapat dipakai untuk versi Windows di PC kantor nanti. GPUI lebih hemat memori tetapi masih sensitif terhadap perubahan versi. Jika kamu menemukan alasan kuat untuk mengganti stack, sampaikan di akhir Fase 0, jangan langsung mengganti.

Periksa versi stabil terbaru setiap dependency di dokumentasi resminya, lalu kunci versinya.

## Notion

### Data source produksi

| Nama | Data source ID |
| :--- | :--- |
| Task Tracker | di `dev/production-ids.json` |
| Project Tracker | di `dev/production-ids.json` |

**Task Tracker**

| Property | Tipe | Isi |
| :--- | :--- | :--- |
| Nama Task | title | |
| Status | status | To-do: `Not started` (default), `Backlog`. In progress: `In progress`, `Waiting for`. Complete: `Done`, `Delegate`, `Decluter` |
| Done | checkbox | |
| Due Date | date | tanggal saja, atau dengan jam |
| Prioritas | select | `Tinggi`, `Sedang`, `Rendah` |
| Project | relation | ke Project Tracker |
| Tags | multi_select | meeting, reporting, akreditasi, bkd/penunjang, penguji, monitoring, ketua, kolokium, revision |
| Catatan | rich text | |
| Assignee | person | tidak dipakai aplikasi |

**Project Tracker** (hanya dibaca): `Nama Proyek` (title), `Kategori` (select: `20 RESEARCH`, `30 SUPERVISION`, `40 SERVICE`, `SPACE`), `Status` (To-do: `Not started`; In progress: `In progress`, `Waiting for`, `Active`; Complete: `Done`, `Decluter`), `Tenggat` (date).

Ejaan `Decluter` memang seperti itu. Jangan diperbaiki.

### Aturan data

- Baris Project Tracker dengan Kategori `SPACE` adalah **area** (misalnya Akademik, NANOSENSE). Baris lain adalah **proyek**. Di sidebar, keduanya dipisah.
- Task tanpa Project berada di **Inbox**.
- Task baru tanpa Due Date berstatus `Not started`; dengan Due Date berstatus `Backlog`. Memberi tanggal pada task `Not started` mengubahnya menjadi `Backlog`, dan menghapus tanggal dari task `Backlog` mengembalikannya ke `Not started`.
- Menyelesaikan task mengisi `Status = Done` **dan** `Done = true` dalam satu request. Membukanya kembali membatalkan keduanya dan memakai aturan tanggal di atas.
- `Delegate` dan `Decluter` termasuk kelompok Complete, jadi tidak tampil di daftar aktif.
- Baca opsi select dan status dari schema saat runtime. Opsi yang tidak dikenal harus tetap tampil dan tidak membuat aplikasi gagal.
- Saat memperbarui, kirim hanya property yang berubah. Jangan pernah menulis ulang isi page.

### Fakta API (per Desember 2026, verifikasi di developers.notion.com sebelum menulis kode)

- Header `Notion-Version: 2026-12-01`, endpoint query `POST /v1/data_sources/{id}/query`.
- Pada versi ini query hanya mengembalikan title kecuali `filter_properties` dikirim. Filter status `equals` hanya cocok dengan nama opsi; untuk kelompok gunakan `group_equals`.
- Batas per connection: 180 request/menit (600 pada paket Business/Enterprise). Query data source: sekitar 3 request/detik.
- Pada 429 dan 529, jeda seluruh antrean sesuai `Retry-After`, lalu gunakan exponential backoff dengan jitter. 429 dengan kode `public_api_request_blocked` tidak boleh diulang.
- Penulisan yang mendapat 503 atau timeout **mungkin sudah tersimpan**. Periksa dulu sebelum mengulang.
- Page di trash tidak muncul di hasil query. Karena itu, penghapusan tidak terdeteksi oleh sync incremental.
- Teks per rich text object maksimal 2.000 karakter.

Autentikasi memakai internal connection yang saya buat sendiri dan hanya diberi akses ke database yang diperlukan. Pandu saya membuatnya di Fase 0.

## Desain sinkronisasi

- **Outbox:** setiap perubahan lokal menulis task dan entri outbox dalam satu transaksi SQLite. Satu worker mengirimkannya berurutan per task dan menggabungkan perubahan beruntun pada task yang sama.
- **Anti-dobel:** setiap task yang dibuat aplikasi mendapat UUID, disimpan di property teks `Client ID`. Sebelum mengulang create yang hasilnya tidak pasti, cari `Client ID` itu di Notion. Hasil query bisa terlambat, jadi beri jeda dan cari lebih dari sekali.
- **Pull incremental:** filter `last_edited_time` dengan `on_or_after` dan overlap beberapa menit karena presisi timestamp terbatas. Proses hasilnya secara idempotent.
- **Rekonsiliasi penuh:** saat aplikasi dibuka dan setiap 6 jam, bandingkan ID semua task aktif. Untuk yang hilang dari hasil query, ambil page-nya untuk memastikan ada di trash, diarsipkan, atau tidak dapat diakses, lalu sembunyikan secara lokal. Jika query gagal atau tidak lengkap, jangan simpulkan ada yang terhapus.
- **Jadwal:** push segera setelah perubahan. Pull saat window mendapat fokus, setiap 60 detik ketika terlihat, dan setiap 5 menit di latar belakang.
- **Konflik:** gabungkan per property. Jika property yang sama berubah di kedua sisi, perubahan lokal yang belum terkirim menang dan nilai Notion yang tertimpa dicatat di log konflik yang bisa saya buka.
- **Status sync** selalu terlihat tetapi tidak mengganggu: tersinkron, *n* menunggu, offline, atau gagal beserta alasannya. Kegagalan permanen harus terlihat, tidak boleh didiamkan.

## Fitur versi 1

**Quick Add**
- Global shortcut (default `Ctrl+Option+Space`, bisa diubah) membuka satu window kecil di atas aplikasi apa pun, termasuk saat fullscreen. Enter menyimpan lalu menutup, Esc membatalkan, dan fokus kembali ke aplikasi sebelumnya.
- Parser Bahasa Indonesia dan Inggris, dengan token yang dikenali disorot saat mengetik:
  - Tanggal: `hari ini`, `besok`, `lusa`, `jumat`, `senin depan`, `25 des`, `3 hari lagi`, `tomorrow`, `next fri`
  - Jam: `jam 14`, `14.30`, `2pm`
  - `#proyek` (fuzzy search proyek dan area), `@tag`, `p1`/`p2`/`p3` = Tinggi/Sedang/Rendah
  - Berulang: `tiap senin`, `setiap 2 minggu`, `tiap tanggal 5`, `every weekday`
- Backspace tepat setelah token yang disorot membatalkan interpretasinya, sehingga kata itu kembali menjadi bagian judul.
- Contoh yang harus benar: `Kirim nilai UTS besok jam 14 #akademik p1`.

**View:** Inbox, Today (overdue terpisah di atas), Upcoming (7 hari), Waiting for, per proyek, per area, pencarian instan, dan selesai 7 hari terakhir.

**Keyboard:** panah atau `j`/`k` untuk berpindah, `x` selesai, `e` edit, `t` jadwal ulang, `m` pindah proyek, `1`/`2`/`3` prioritas, `/` cari, `Cmd+K` command palette, `Cmd+Z` undo, `Cmd+O` buka page di Notion. Jadwal ulang massal untuk task overdue.

**Task berulang:** simpan aturannya di property teks `Recurrence` (format RRULE). Saat diselesaikan, baris lama tetap Done sebagai riwayat dan satu baris baru dibuat dengan tanggal berikutnya. `Client ID` baris baru diturunkan secara deterministik dari baris lama dan tanggal berikutnya, supaya tidak dobel. Undo ikut membatalkan baris baru itu.

**Sistem:** ikon menu bar dengan jumlah task hari ini, notifikasi lokal untuk task yang memiliki jam, launch at login (opsional), dan mode terang/gelap mengikuti sistem.

**Tidak termasuk versi 1:** editor isi page, kolaborasi, statistik, versi mobile, versi Windows, fitur AI. Jangan menambahkannya. (Kanban semula ada di sini. Sejak 2026-12-27 Hari ini punya kanban, atas permintaan pengguna.)

## Tampilan

Tenang dan lapang seperti Things 3: sidebar abu, satu daftar di atas putih, font sistem, satu warna aksen biru. Warna lain hanya untuk prioritas, overdue, dan ikon lima daftar utama. Setiap baris berisi checkbox, judul dengan proyek di bawahnya, dan tanggal. Animasi maksimal 150 ms dan mengikuti Reduce Motion. Jangan meniru logo atau aset Todoist maupun Things.

## Target performa (build release, 2.000 task)

| Ukuran | Target |
| :--- | :--- |
| Shortcut sampai Quick Add siap diketik | < 100 ms |
| Enter sampai tersimpan di SQLite | < 20 ms |
| Berpindah view atau mencari | < 50 ms |
| Cold start sampai daftar tampil | < 1 detik |
| Memori idle, termasuk proses WebView | < 200 MB |
| CPU idle | mendekati 0% |

Ukur dan laporkan angka sebenarnya. Jika target tidak tercapai, katakan apa adanya beserta penyebabnya.

## Fase kerja

Buat `CLAUDE.md` ringkas berisi prinsip, arsitektur, dan perintah penting. Commit lokal di setiap akhir fase. Jangan push ke remote kecuali diminta.

**Fase 0: verifikasi dan rencana.** Periksa lingkungan dan dokumentasi API. Pandu saya membuat internal connection dan sebuah page uji. Beri connection akses ke page uji saja, bukan ke database produksi. Sediakan perintah dengan input tersembunyi untuk menyimpan token ke Keychain. Buat dua database uji lewat API dengan schema yang sama ditambah `Client ID` dan `Recurrence`, lalu isi dengan data fiktif. Buktikan create, update, query, dan trash berfungsi. **Berhenti, tunjukkan rencana dan risiko, lalu tunggu persetujuan saya.**

**Fase 1: core dan sync.** `picu-core` lengkap dengan CLI kecil untuk mencobanya. Uji dengan mock server: 429, 503 setelah tersimpan, timeout, offline, proses mati di tengah push, konflik, pagination, dan page yang masuk trash.

**Fase 2: window utama.** Semua view, keyboard, undo, dan status sync.

**Fase 3: Quick Add.** Global shortcut, parser dengan unit test berbasis tabel (minimal 60 kasus, termasuk pergantian bulan dan tahun), menu bar, dan notifikasi.

**Fase 4: berulang, performa, dan paket.** Recurrence, pengukuran target performa, serta build `.app` ke `/Applications`. Gunakan identitas code signing yang tetap agar Keychain tidak meminta izin ulang setelah setiap build. **Berhenti dan minta saya mencobanya dengan database uji.**

**Fase 5: pindah ke produksi.** Kerjakan hanya setelah saya setuju, dan berurutan:
1. Pandu saya memberi connection akses ke Task Tracker dan Project Tracker. Jalankan mode **read-only** terhadap produksi, lalu bandingkan jumlah dan isi task dengan Notion.
2. Minta persetujuan untuk menambah property `Client ID` dan `Recurrence` di Task Tracker.
3. Ekspor cadangan kedua database ke JSON lokal.
4. Aktifkan mode tulis dan uji dengan satu task baru.

Fase 1 sampai 4 boleh dikerjakan tanpa meminta izin di antaranya. Jika suatu keputusan mengubah cakupan, data produksi, atau stack, tanyakan dulu. Di akhir setiap fase, laporkan singkat: apa yang berfungsi, hasil uji, angka performa bila ada, dan apa yang belum beres.

## Selesai berarti

- Semua test lulus, dan `cargo clippy` serta pemeriksaan TypeScript bersih.
- 100 task yang dibuat offline, dengan aplikasi ditutup paksa di tengah sync, menghasilkan tepat 100 page di database uji.
- Aplikasi dapat dipakai penuh tanpa mouse dan tanpa jaringan.
- `README.md` menjelaskan build, update, lokasi data, pencabutan token, dan cara menambah task dari iPhone lewat Shortcuts (request `POST /v1/pages`) beserta risikonya, karena token tersimpan sebagai teks di dalam shortcut. Sarankan connection terpisah untuk iPhone.

Mulai dari Fase 0.
