# Rancangan: deadline berupa rentang tanggal

Tanggal: 30 Desember 2026. Status: disetujui 30 Desember 2026. Selesai diuji di database uji. Terpasang di produksi sejak 30 Desember 2026.

## Tujuan

Tugas yang di Notion punya tanggal awal dan akhir tampil dan bisa diubah sebagai rentang di Picu. Tanggal awal berarti
mulai dikerjakan, tanggal akhir berarti deadline.

Berhasil jika:

- tugas 1–22 Januari ada di Hari ini sejak 1 Januari, dan baru terlambat pada 23 Januari;
- rentang bisa dibuat, diubah, dan dihapus dari form edit, lalu sampai di Notion sama persis;
- menjadwalkan ulang tidak pernah menggeser tanggal akhir ke tanggal yang tidak dipilih pengguna;
- tugas tanpa rentang berperilaku sama seperti di 1.4.0, termasuk tugas berjam dan tugas berulang.

## Keadaan sekarang

`Due` di core sudah punya `end`. Sinkronisasi membaca dan menulisnya, dan Calendar memakainya. Yang membuangnya adalah
`Row` di `app.rs`, yang hanya memberi UI tanggal awal. Akibatnya, berdasarkan pembacaan kode:

- tugas 1–22 Januari terlambat sejak 2 Januari;
- `T` lalu "Besok" pada 2 Januari menggeser seluruh rentang menjadi 3–24 Januari, juga di Notion;
- menambahkan jam lewat form edit menghapus tanggal akhir;
- konflik yang hanya berbeda di tanggal akhir tampil sebagai dua nilai yang sama.

Rentang hari sudah dipakai di Notion. Rentang yang berulang dan rentang berjam yang melewati satu hari belum dipakai,
tetapi aturannya tetap ditentukan di bawah.

## Istilah

- **Rentang hari**: tanpa jam, dan tanggal akhirnya setelah tanggal awal.
- **Deadline**: tanggal akhir jika ada, selain itu tanggal awal. Ini berlaku juga untuk tugas berjam.
- Tanggal akhir yang sama dengan atau sebelum tanggal awal dianggap tidak ada. Nilainya di Notion dibiarkan sampai
  pengguna mengubah tanggalnya.

## Yang terlihat

| Tempat | Aturan |
|---|---|
| Hari ini, hitungan di sidebar dan menu bar | Sejak tanggal awal, seperti sekarang |
| Bagian "Terlambat", `⇧T` | Hanya setelah deadline lewat |
| Upcoming | Di tanggal awalnya, seperti sekarang |
| Urutan bawaan, kecuali di Selesai | Menurut deadline, lalu jam mulai, lalu prioritas |
| Baris tugas | `1–22 Jan`, `30 Jan – 2 Feb`. Tahun muncul jika bukan tahun ini |
| Warna tanggal | Merah setelah deadline, hijau pada hari deadline, netral selama berjalan |
| Filter Deadline | Menurut deadline. Tugas 1–22 Januari pada 5 Januari masuk "Setelah itu", bukan "Hari ini" |
| Kalender bulan | Sekali, di tanggal awal, dengan `s.d. 22 Jan` di depan judul. Merah setelah deadline |
| Pesan setelah tugas berulang selesai | `Berikutnya 1–22 Feb` |
| Log konflik | Rentang lengkap |

Tugas berjam di hari yang sama, misalnya 09.00–11.30, tetap tampil dengan jam mulainya saja.

Akibat yang disetujui: tugas dengan rentang tiga minggu ada di Hari ini selama tiga minggu.

## Mengubah tanggal

### Dengan `T` atau `⇧T`

| Tugas | Hasil |
|---|---|
| Rentang hari, tanggal baru sebelum deadline | Tanggal awal berubah, deadline tetap |
| Rentang hari, tanggal baru sama dengan atau setelah deadline | Menjadi satu tanggal, yaitu tanggal baru |
| Rentang hari, dengan jam yang diketik | Menjadi satu waktu, karena rentang hari tidak punya jam. Jika deadline lama setelah tanggal baru, pesan menambahkan "Rentang sampai 22 Jan dihapus" |
| Tugas berjam | Durasi tetap, seperti sekarang |
| Tanpa tanggal | Kedua tanggal dihapus |

`⇧T` hanya mengenai tugas yang deadline-nya sudah lewat, jadi rentang di sana selalu menjadi satu tanggal. Semuanya bisa
dibatalkan dengan undo.

### Di form edit

Di bawah tanggal dan jam ada isian tanggal "Sampai", kosong dan bertuliskan "Tanpa rentang".

- "Sampai" mati jika tanggal awal kosong atau jam terisi.
- Jam mati jika "Sampai" terisi dan jam kosong. Jadi rentang harus dikosongkan dulu sebelum diberi jam, dan tidak ada
  yang hilang diam-diam.
- "Sampai" sebelum tanggal awal ditolak form lewat `min`. Sama dengan tanggal awal berarti tanpa rentang.
- "Hapus" mengosongkan ketiganya.
- Selama "Sampai" terisi, label tanggal awal menjadi "Mulai", karena deadline-nya ada di "Sampai".
- Rentang berjam beberapa hari dari Notion menampilkan jam dan "Sampai", dengan "Sampai" mati. Mengubah tanggal atau
  jamnya mempertahankan durasi. Mengosongkan jam mengubahnya menjadi rentang hari.
- Tanggal hanya dikirim ke core jika salah satu dari ketiganya berubah.

### Tugas berulang

Tugas berikutnya memindahkan rentang secara utuh, seperti sekarang: 1–22 Januari tiap bulan menjadi 1–22 Februari. Aturan
`T` tidak berlaku di sini, jadi pemindahan utuh dipisahkan dari `reschedule`. `withdraw_next` membandingkan dengan hasil
`repeated`, jadi keduanya harus tetap memakai fungsi yang sama.

## Perubahan kode

| Berkas | Isi |
|---|---|
| `crates/picu-core/src/model.rs` | `Due::until`: hari terakhir setempat, jika setelah hari pertama. `reschedule` memakai aturan `T`. Pemindahan utuh pindah ke `repeated` |
| `crates/picu-core/src/store.rs` | Kunci urutan memakai deadline. `shows` tidak berubah |
| `crates/picu-core/src/app.rs` | `Row` mendapat `until`. `When` mendapat `end`, yang diabaikan jika ada jam. Tanpa jam, `Update` menulis tanggal awal dan akhir apa adanya |
| `src/lib/backend.ts` | `until` di `Task`, `end` di perintah `update` |
| `src/lib/dates.ts` | Label rentang dengan `Intl.DateTimeFormat.formatRange` |
| `src/lib/list.ts` | `deadline(task)`, satu-satunya tempat aturan itu di UI. Filter memakainya |
| `src/App.svelte` | Bagian "Terlambat" dan "Hari ini", pesan `T`, pesan tugas berikutnya |
| `src/lib/Row.svelte`, `Month.svelte`, `Details.svelte` | Label dan warna |
| `src/lib/Editor.svelte` | Isian "Sampai" |
| `README.md`, `CLAUDE.md`, `Cargo.toml` | Cara pakai, aturan baru, versi 1.5.0 |

Tidak ada migrasi, tabel baru, properti Notion baru, atau dependensi baru. `calendar`, `sync`, `notion`, `todoist`, dan
`reminders` tidak berubah.

`formatRange` sudah dicoba dengan `id-ID` di Node dan JavaScriptCore di Mac ini. Hasilnya `1–22 Jan`, `30 Jan – 2 Feb`, dan
`28 Des 2026 – 5 Jan 2027`.

### Yang mudah salah

- Bagian "Hari ini" sekarang menyaring `date >= today`. Jika hanya "Terlambat" yang diubah, rentang yang sedang berjalan
  tidak masuk bagian mana pun dan hilang dari layar. Keduanya harus memakai `deadline`.
- `clearDue` mengosongkan isian dua kali karena WebKit. "Sampai" harus ikut di sana, dan dalam gaya `.empty`.
- `Escape` di isian tanggal menutup kalendernya, bukan form. "Sampai" memerlukan hal yang sama.

## Pengujian

**Core**, dalam tabel tes yang ada:

- `reschedule`: setiap baris di "Dengan `T` atau `⇧T`". Tes `rescheduling_keeps_time_and_duration` kini mengharapkan rentang
  hari bergeser utuh, jadi bagian itu diubah dengan sengaja.
- `repeated`: rentang tetap bergeser utuh, dan membuka lagi tugas tetap menarik kembali penerusnya yang belum disentuh.
- `Update`: membuat, mengubah, dan menghapus rentang; menyimpan field lain tidak menyentuhnya.
- Urutan: rentang yang sedang berjalan ada di bawah tugas yang deadline-nya hari ini.
- Sinkronisasi: rentang yang dibuat di Picu sampai di server tiruan dengan `end`, dan penghapusannya mengirim `end: null`.

**UI**: label rentang, `deadline`, dan filter di tes `dates` dan `list`.

**Di aplikasi**, dengan `PICU_DIR` ke folder `uji`:

- isian "Sampai" di WebKit: kosong, setengah terketik, dihapus, ditolak, mati;
- buat rentang di Picu dan periksa di Notion uji, lalu sebaliknya;
- `T`, `⇧T`, dan undo pada rentang yang berjalan dan yang terlambat.

## Tahapan

1. Core dan tesnya.
2. UI dan tesnya.
3. Percobaan di aplikasi dengan data `uji`.
4. Pemasangan ke produksi, setelah disetujui. Cadangan dibuat lebih dulu dengan `dev/production.py backup`.

## Batasan

- Kalender bulan hanya menampilkan rentang di bulan tanggal awalnya. Rentang yang dimulai bulan lalu tidak terlihat di
  bulan ini, tetapi tetap ada di Hari ini.
- `T` pada tugas berjam yang berlangsung beberapa hari tetap menggeser akhirnya, karena durasinya yang dipertahankan.
- Notifikasi tetap hanya untuk tugas berjam, pada jam mulainya.
- Mirror Todoist mengirim tanggal awal. Jika dinyalakan lagi, rentang yang berjalan tampak terlambat di Todoist.

## Tidak termasuk

Rentang di Quick Add (`1–22 jan` rawan tertukar dengan judul seperti "Bab 1–3"), batang memanjang di kalender bulan, rentang
berjam dari form, rentang di Todoist, dan pengingat menjelang deadline.
