# Rancangan: halaman Kuliah

Tanggal: 30 Desember 2026. Status: disetujui 30 Desember 2026. Selesai diuji di database uji. Menyala di produksi sejak 30 Desember 2026.

## Tujuan

Setelah mengajar, pengguna membuka Picu, menekan satu tombol, menulis satu baris catatan, dan selesai, tanpa meninggalkan
keyboard. Data tetap di Notion: Lecture Logs (satu baris satu pertemuan) dan Course Offerings (satu baris satu mata
kuliah di satu semester).

Picu hanya mengubah pertemuan yang sudah ada. Tidak ada create, hapus, atau pindah tanggal. Karena itu tidak ada yang bisa
ganda, dan `Client ID` tidak diperlukan.

## Hasil pembuktian, 30 Desember 2026

Di database uji, dengan `Notion-Version: 2026-12-01` (`dev/notion_probe.py prove-lectures` dan `share-limit`).

| Yang diperiksa | Hasil | Akibat bagi desain |
|---|---|---|
| Baca dan tulis | Lolos. Property yang tidak dikirim tidak berubah, dan semua yang ditulis bisa dikosongkan | Kirim hanya yang diubah |
| `Tanggal` dengan jam | `2026-12-28T09:00:00.000+07:00`, dengan offset seperti saat ditulis | Ubah ke waktu lokal. `Due` yang ada sudah melakukannya |
| `Tanggal` tanpa jam | `2026-12-28`, `end` berisi `null` atau tanggal terakhir | Panjang teks membedakan ada atau tidaknya jam |
| Tanpa tanggal | Seluruh `date` berisi `null` | Dihitung di satu baris, tidak ditampilkan per hari |
| Tulisan yang sama dua kali | Tidak mengubah nilai | Request yang hasilnya tidak pasti boleh diulang |
| 60 potongan berformat, 30 mention | Utuh dari page maupun query | Tidak perlu endpoint property terpisah. Dokumentasi hanya menjamin 25 mention |
| Option yang tidak ada di skema | **Diterima, dan Notion menambahkannya ke skema** | Periksa option sebelum setiap penulisan |
| Page di trash | Hilang dari query, masih terbaca dengan `in_trash: true`. Menulis ditolak dengan 400, bukan 404 | Baca page sebelum menulis |
| Jeda query setelah menulis | 0,4 detik (satu percobaan) | `grace` 10 detik milik tugas cukup |
| Dua klien, satu token | **Keduanya kena 429 pada detik yang sama**, setelah 117 dan 127 request dalam 45,6 detik. `Retry-After` 26 | Lihat di bawah |

### Satu token, dua engine

Jatah request berlaku per connection, bukan per engine atau per database. Alasannya tertulis di jawaban Notion:
`public_api_request_rate_limit`. Jadi dua engine memang bisa saling menunda, tetapi tidak saling merusak: 429 berarti
request tidak diterapkan, dan masing-masing `Client` menunggu sendiri sesuai `Retry-After`.

Pembatas bersama tidak dibuat. Beban kuliah sekitar 2 sampai 5 request tiap 5 menit, jauh di bawah jatah. Selama menunggu,
UI tetap membaca SQLite. Yang tidak diuji adalah batas workspace, yang menurut dokumentasi dihitung terpisah.

## Struktur

| Bagian | Isi |
|---|---|
| `picu-core::lectures` (baru) | `Store` untuk `lectures.db`, pemetaan property, `Engine`, dan pengelompokan pekan. Tanpa Tauri |
| `picu-core::notion` | Visibilitas `pub(crate)`, dan pemeriksaan "page sudah tidak ada" menjadi fungsi `gone` |
| `picu-core::store` | Pembukaan database (`connect`) dan pembacaan konflik menjadi fungsi, supaya aturan tulis ke disk sama |
| `picu-core::app` | Perintah kuliah, langkah undo, dan gabungan pengingat |
| `src-tauri/src/lectures.rs` (baru) | Thread, sakelar, dan status, mengikuti `todoist.rs` |
| `src/lib/Lectures.svelte` (baru) | Halaman. Aturan pengelompokan tetap di core |

`picu.db` tidak dimigrasi dan `outbox` tidak disentuh. Engine kuliah memegang koneksi sendiri dan kunci
`picu.lectures.lock`. `Client`-nya juga terpisah: jeda retry terjadi di dalam `send`, jadi satu klien bersama akan membuat
gangguan kuliah menahan tugas.

## Penyimpanan

Tabel `logs`: `id` (ID page), `url`, `base`, `patch`, `sent`, `failed`, `hidden`, `pushed_at`. Ditambah `offerings`, `conflicts`,
dan `meta`.

- Yang terlihat selalu `base` ditimpa `patch`, dihitung saat dibaca. Perubahan dan tampilannya jadi satu transaksi.
- `patch` hanya memuat field yang diubah. Field yang kembali sama dengan `base` dibuang, kecuali `sent` terisi.
- `sent` adalah patch yang sedang di jalan, disimpan sebelum request keluar.
- `Done` tidak pernah masuk `patch`. Saat `status` dikirim, `Done` ikut: benar untuk `Terlaksana`, salah untuk yang lain.
  Data lama yang `Done`-nya berbeda dibiarkan.

### Mengapa `sent` diperlukan

Catatan "A" diubah menjadi "B" dan dikirim. Sebelum jawaban datang, pengguna mengembalikannya ke "A". Tanpa `sent`, "A" sama
dengan `base` dan dibuang dari `patch`. Jawaban lalu menjadikan `base` "B", dan edit terakhir hilang. Dengan `sent`, "A"
bertahan dan dikirim berikutnya. Kolom ini juga bertahan setelah force quit.

### Satu putaran kirim, per pertemuan

1. Baca page. Jika sudah tidak ada, sembunyikan baris dan simpan `patch`-nya.
2. Ganti `base` dengan isi page, dan catat konflik.
3. Periksa option terhadap skema. Yang tidak dikenal membuat pertemuan itu gagal, yang lain tetap jalan.
4. Simpan `patch` sebagai `sent`, lalu kirim. Jika Notion sudah memuat nilai itu, tidak ada yang dikirim.
   Jika `sent` lama berisi nilai lain, tetap ditulis: request yang hasilnya tidak pasti masih bisa mendarat belakangan.
5. Berhasil: `base` menjadi jawaban Notion, dan dari `patch` dibuang hanya field yang nilainya masih sama dengan `sent`.
   Hasil tidak pasti: `sent` dibiarkan, dan putaran berikutnya mulai lagi dari langkah 1.

### Konflik

Satu fungsi mengganti `base`, untuk kirim maupun tarik. Nilai Notion dicatat sebagai tertimpa jika field itu ada di `patch` dan
nilainya berbeda dari `base` lama, `patch`, dan `sent`. Jika hanya langkah kirim yang memeriksa, tarikan yang lebih dulu
datang akan mengganti `base` dan menghapus jejaknya.

Celah yang tersisa sama dengan tugas: edit di Notion antara langkah 1 dan 4 tidak tercatat, karena API tidak punya
penulisan bersyarat.

### Tarikan

Semua baris kedua database, tiap 5 menit, tiap 15 menit di latar, dan saat jendela difokuskan jika yang terakhir lebih dari
1 menit lalu. `last_edited_time` tidak dipakai. Baris yang nilainya sama tidak ditulis, dan `changes` hanya naik jika ada
yang berubah. Pertemuan yang tidak muncul dibaca langsung sebelum disembunyikan.

Skema dibaca pada setiap tarikan. Property hilang atau berubah tipe menghentikan engine kuliah dengan pesan yang menyebut namanya, sampai pengguna mencoba
lagi. Satu pertemuan yang tidak terbaca tidak menahan tarikan, karena hanya tarikan yang bisa menyebut namanya. `meta` mencatat tarikan pertama yang lengkap, untuk membedakan "tidak ada kuliah pekan ini" dari "belum pernah ditarik".

## Undo

`⌘Z` harus mengikuti urutan kejadian di dua store. `App` memegang `Option<lectures::Store>` di samping store tugas, dan
tumpukan undo yang ada mendapat dua jenis langkah baru:

| Aksi | Langkah | Yang diurungkan |
|---|---|---|
| `X`, catatan, atau form edit | `Lecture(id, patch)` | Nilai sebelumnya |
| `G` lalu simpan tugas | `Assigned(tugas, id, patch)` | Tugas dan centang `Ada Tugas` sekaligus |

- Satu tumpukan berarti urutannya benar tanpa penanda waktu atau penggabungan.
- `X` lalu catatan adalah dua langkah.
- `G` menyimpan tugas dulu, baru mencentang. Keduanya berada di dua berkas, jadi tidak bisa satu transaksi. Jika centang
  gagal, tugas tetap ada dan pesannya tampil.
- Jika `lectures.db` tidak bisa dibuka, nilainya `None`. Tugas berjalan seperti biasa.
- Mematikan fitur membuang langkah kuliah dari tumpukan. Dari `Assigned`, bagian tugasnya tetap bisa diurungkan.

Dua tumpukan dengan nomor urut bersama tidak dipilih: lebih banyak kode untuk hasil yang sama.

Perintah kuliah hanya memberi sinyal ke engine kuliah. `Undo` memberi sinyal ke keduanya.

## Tampilan

| Aturan | Ketentuan |
|---|---|
| Lewat | Jam selesai sudah lewat. Tanpa jam selesai, tanpa jam, atau rentang hari: setelah hari terakhirnya berakhir |
| Belum dicatat | Lewat dan `Terjadwal`, termasuk yang terjadi hari ini, terlama di atas. Hanya di pekan berjalan |
| Pekan ini | Senin sampai Minggu, termasuk hari yang sudah lewat, supaya catatan yang baru ditulis bisa diedit |
| Pekan lain | Semua pertemuan pekan itu per hari, termasuk yang belum dicatat |
| Rentang | Di hari pertamanya, beserta rentangnya |
| Tab | Pekan ini (termasuk Belum dicatat), Belum terlaksana, Mata kuliah. `⌘9` selalu membuka Pekan ini, `C` berpindah |
| Belum terlaksana | Status `Terjadwal`, `Ditunda`, atau kosong, dari pekan mana pun: sudah lewat, akan datang, tanpa tanggal |
| Tanpa tanggal | Yang belum terlaksana ada di tab itu. Sisanya satu baris berisi jumlahnya, dengan tautan ke Notion |
| Status kosong | Seperti `Terjadwal`. `Arsip` tidak ditampilkan dan tidak ditawarkan |
| Mata kuliah aktif | `Status` bernilai `Aktif`. Tampil sebagai kartu, seperti halaman Area |
| Nama pertemuan | Judul page (`Log`), juga di toast dan konflik. Tanpa judul: mata kuliah dan nomornya. Mata kuliah menjadi label berwarna |
| Teks awal `G` | Selalu mata kuliah dan nomornya. Tanpa nomor: judulnya |
| Terpilih saat dibuka | Pertemuan hari ini yang terakhir selesai dan belum dicatat, lalu yang sedang berlangsung, lalu baris pertama |

- Baris yang catatannya sedang ditulis tetap di tempatnya sampai kolomnya ditutup.
- Kolom catatan berupa `textarea`. `input` akan membuang baris baru dari catatan lama. `Enter` menyimpan, `⇧Enter` baris baru.
- `G` memberi `Composer` teks awal yang juga masuk ke `ignored`, mekanisme parser yang sudah ada. Nama seperti
  "Medan Senin" tidak terbaca sebagai tanggal.
- `App` meneruskan tombol ke halaman ini hanya saat halaman Kuliah terbuka.

## Pengingat

`App::agenda` menggabungkan pengingat tugas dan kuliah, lalu mengurutkannya, sebelum `reminders::schedule`. Batas 50 dengan
begitu berlaku untuk gabungannya. ID kuliah diawali `kuliah:`, sedangkan ID tugas berupa UUID. Teks notifikasi ikut di dalam
`Reminder`.

Klik notifikasi bisa datang sebelum halaman siap, saat macOS baru membuka Picu. Pertemuan yang diklik disimpan di shell dan
diambil UI ketika siap.

Event `lectures` hanya memicu UI untuk menanyakan status lagi. Jawaban sakelar bisa tiba setelah event yang lebih baru dan
menimpanya, sehingga status tertahan di "Menyinkronkan" (terjadi saat uji Fase 2).

Uji klik notifikasi butuh `PICU_DIR` di `LSEnvironment` pada `Info.plist` bundle uji: aplikasi yang dibuka macOS lewat klik
tidak menerima variabel dari `open --env` dan akan membuka data produksi.

## Pengaturan

```json
"lectures": { "logs": "…", "offerings": "…", "enabled": true }
```

Mati selama blok ini tidak ada atau `enabled` tidak bernilai benar. Saat mati: tidak ada `lectures.db`, tidak ada request, dan
tidak ada entri sidebar atau `⌘9`. Tanpa kedua ID, sakelar menjelaskan ID mana yang belum diatur.

## Galat

| Keadaan | Yang terjadi |
|---|---|
| Offline | Perubahan tersimpan dan dikirim nanti. Statusnya di baris Kuliah |
| `lectures.db` tidak terbaca | Rincian menyebut alasannya, tidak pernah "sudah ada di Notion" |
| Akses ditolak, property hilang | Kuliah berhenti dengan alasannya. Tugas tetap sinkron |
| Page hilang dengan perubahan lokal | Teks catatan tampil di rincian sampai pengguna membuangnya |
| Option tidak dikenal | Pertemuan itu gagal dengan nama option-nya. Yang lain tetap terkirim |
| 429 | Ditunggu sesuai `Retry-After`, terpisah dari tugas |

## Tidak termasuk

Kalender kuliah, presensi, nilai, bank soal, Lecture Tracker, eLOK, isi page, dan membuat atau menghapus pertemuan.
