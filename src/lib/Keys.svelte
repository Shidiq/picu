<script lang="ts">
  // Every keyboard shortcut. Keep it in step with the key handlers in App, Composer, Editor and Lectures.
  import { shortcut } from './backend.ts'

  let { kuliah, onclose }: { kuliah: boolean; onclose: () => void } = $props()

  let dialog: HTMLDialogElement
  let quickAdd = $state('')

  $effect(() => dialog.showModal())
  shortcut().then((keys) => (quickAdd = keys), () => (quickAdd = 'tidak aktif'))

  /** What it does, then the keys; each string is one way to do it. */
  type Group = { name: string; keys: [string, ...string[]][] }

  const LECTURES: Group = {
    name: 'Di Kuliah',
    keys: [
      ['Buka Kuliah', '⌘9'],
      ['Berpindah', '↑ ↓', 'J K'],
      ['Ganti antara pekan ini, belum terlaksana, dan mata kuliah', 'C'],
      ['Pekan sebelumnya, pekan berikutnya', '← →'],
      ['Tandai Terlaksana lalu tulis catatan, atau kembalikan ke Terjadwal', 'X'],
      ['Simpan catatan', 'Enter'],
      ['Baris baru di catatan', '⇧Enter'],
      ['Tutup catatan tanpa menyimpan', 'Esc'],
      ['Edit topik, catatan, status, dan mode', 'E', 'Enter'],
      ['Buat tugas dari pertemuan', 'G'],
      ['Buka di Notion', '⌘O'],
    ],
  }

  const groups: Group[] = $derived([
    {
      name: 'Umum',
      keys: [
        ['Quick Add di atas aplikasi apa pun', quickAdd],
        ['Semua perintah', '⌘K'],
        ['Urungkan', '⌘Z'],
        ['Sinkronkan sekarang', '⌘R'],
        ['Pengaturan', '⌘,'],
        ['Daftar pintasan ini', '⌘/'],
      ],
    },
    {
      name: 'Di daftar',
      keys: [
        ['Berpindah', '↑ ↓', 'J K'],
        ['Tambah tugas', 'A', '⌘N'],
        ['Cari', '/', '⌘F'],
        ['Buka Inbox sampai Selesai', '⌘1 – ⌘6'],
        ['Semua area, semua proyek', '⌘7', '⌘8'],
        ['Ganti antara daftar, kanban (Hari ini), dan kalender', 'C'],
        ['Di kanban: pindah kolom', '← →'],
        ['Di kanban: geser tugas ke kolom sebelah', '⇧← ⇧→'],
        ['Selesaikan, atau buka lagi', 'X'],
        ['Edit', 'E', 'Enter'],
        ['Jadwalkan ulang', 'T'],
        ['Jadwalkan ulang semua yang terlambat', '⇧T'],
        ['Pindahkan ke proyek lain', 'M'],
        ['Prioritas Tinggi, Sedang, Rendah', '1 2 3'],
        ['Buka di Notion', '⌘O'],
      ],
    },
    // Like the page itself, shown only while it is switched on.
    ...(kuliah ? [LECTURES] : []),
    {
      name: 'Saat menulis',
      keys: [
        ['Simpan tugas baru', 'Enter'],
        ['Pakai saran proyek atau tag', 'Tab'],
        ['Kembalikan kata yang disorot ke judul', 'Backspace'],
        ['Simpan form edit', '⌘Enter'],
        ['Tutup tanpa menyimpan', 'Esc'],
      ],
    },
  ])
</script>

<dialog bind:this={dialog} {onclose} aria-label="Pintasan keyboard">
  {#each groups as group (group.name)}
    <h2>{group.name}</h2>
    <dl>
      {#each group.keys as [action, ...keys] (action)}
        <div>
          <dt>{action}</dt>
          <dd>
            {#each keys as key, i (key)}{i ? ' atau ' : ''}<kbd>{key}</kbd>{/each}
          </dd>
        </div>
      {/each}
    </dl>
  {/each}
</dialog>

<style>
  dialog {
    padding: 16px;
    overflow-y: auto;
  }

  h2 {
    margin: 16px 0 4px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }

  h2:first-child {
    margin-top: 0;
  }

  dl {
    margin: 0;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 2px 0;
  }

  dd {
    flex: none;
    margin: 0;
    color: var(--muted);
  }

  kbd {
    color: var(--text);
  }
</style>
