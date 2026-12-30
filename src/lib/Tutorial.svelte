<script lang="ts">
  // How to use Picu. Every phrase shown here is also in the parser's test tables.
  import { shortcut } from './backend.ts'

  let { kuliah, onclose }: { kuliah: boolean; onclose: () => void } = $props()

  let dialog: HTMLDialogElement
  let quickAdd = $state('')

  $effect(() => dialog.showModal())
  shortcut().then((keys) => (quickAdd = keys), () => {})

  const WRITING = [
    ['Tanggal', 'besok', 'jumat', '25 des', '3 hari lagi'],
    ['Jam', 'jam 14', 'jam 2 siang'],
    ['Proyek atau area', '#akademik'],
    ['Tag', '@meeting'],
    ['Prioritas Tinggi, Sedang, Rendah', 'p1', 'p2', 'p3'],
    ['Berulang', 'tiap senin', 'tiap tanggal 5'],
  ] as const
</script>

<dialog bind:this={dialog} {onclose} aria-label="Tutorial">
  <!-- It takes the focus, so the arrow keys scroll it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="body" tabindex="0" role="region" aria-label="Isi tutorial">
    <h2>1. Tulis tugas dalam satu baris</h2>
    <p>
      {#if quickAdd}Tekan <kbd>{quickAdd}</kbd> dari aplikasi apa pun, atau <kbd>A</kbd> di jendela ini.{:else}Tekan
        <kbd>A</kbd> di jendela ini.{/if}
      Ketik seperti contoh ini, lalu Enter:
    </p>
    <p class="example">Kirim nilai UTS <mark>besok jam 14</mark> <mark>#akademik</mark> <mark>p1</mark></p>
    <dl>
      {#each WRITING as [what, ...phrases] (what)}
        <div>
          <dt>{what}</dt>
          <dd>{#each phrases as phrase (phrase)}<code>{phrase}</code>{/each}</dd>
        </div>
      {/each}
    </dl>
    <p>
      Bagian yang disorot tidak masuk ke judul. Kalau salah dikenali, tekan Backspace tepat setelahnya. Tanpa proyek, tugas
      masuk ke Inbox.
    </p>

    <h2>2. Kerjakan dari Hari ini</h2>
    <p>
      Tugas yang terlambat ada di atas. Pilih dengan <kbd>↑</kbd> <kbd>↓</kbd>, lalu <kbd>X</kbd> untuk selesai,
      <kbd>T</kbd> untuk jadwal ulang, <kbd>M</kbd> untuk pindah proyek, atau <kbd>E</kbd> untuk edit.
    </p>
    <p>
      Tekan <kbd>C</kbd> untuk melihatnya sebagai kanban. Geser tugas ke kolom lain untuk mengubah statusnya, atau ke Selesai
      untuk menyelesaikannya.
    </p>
    <p>
      Salah tekan? <kbd>⌘Z</kbd> mengurungkan. Tepat setelah menambah tugas, <kbd>⌘Z</kbd> juga memindahkan page-nya ke trash
      Notion.
    </p>

    <h2>3. Tugas berulang</h2>
    <p>
      Tulis <code>tiap senin</code> saat menambah, atau isi "Berulang" di form edit. Saat tugas selesai, Picu membuat tugas
      berikutnya dengan tanggal setelah hari ini. Kosongkan "Berulang" untuk berhenti.
    </p>

    <h2>4. Subtugas</h2>
    <p>
      Buka tugas dengan <kbd>E</kbd>, tulis di kolom "Subtugas", lalu Enter. Tugas yang sudah ada bisa dipindahkan ke bawah
      tugas lain lewat "Tugas induk". Menyelesaikan induknya ikut menyelesaikan subtugas yang masih aktif.
    </p>

    <h2>5. Menambah langsung di Notion</h2>
    <p>
      Cukup isi Nama Task. Biarkan Client ID kosong, dan jangan hapus kolomnya. Untuk tugas berulang, isi "Berulang" dari Picu,
      karena kolom Recurrence memakai format khusus.
    </p>
    <p>Tugas dari Notion muncul paling lama 1 menit saat jendela Picu terlihat, atau 5 menit di latar belakang.</p>

    <h2>6. Offline dan sinkronisasi</h2>
    <p>
      Semua perubahan tersimpan di Mac ini dulu, lalu dikirim ke Notion. Tanpa internet pun Picu tetap bisa dipakai. Statusnya
      ada di kiri bawah: klik untuk melihat alasan kalau ada yang gagal.
    </p>

    {#if kuliah}
      <h2>7. Kuliah</h2>
      <p>
        Selesai mengajar, tekan <kbd>⌘9</kbd>, lalu <kbd>X</kbd>. Pertemuan yang baru selesai sudah terpilih dan ditandai
        Terlaksana. Tulis catatannya, lalu Enter. <kbd>G</kbd> membuat tugas dari pertemuan itu.
      </p>
      <p>
        Pertemuan dan tanggalnya disiapkan di Notion. Picu mengingatkan pada jam selesai, jika pertemuan itu punya jam mulai
        dan jam selesai.
      </p>
    {/if}

    <p class="more">Semua perintah ada di <kbd>⌘K</kbd>, semua pintasan di <kbd>⌘/</kbd>.</p>
  </div>
  <footer>
    <button class="button primary" onclick={onclose}>Tutup</button>
  </footer>
</dialog>

<style>
  dialog {
    width: min(560px, calc(100vw - 32px));
  }

  .body {
    max-height: calc(100vh - 190px);
    padding: 16px 16px 4px;
    overflow-y: auto;
  }

  .body:focus-visible {
    outline: none;
  }

  h2 {
    margin: 20px 0 4px;
    font-size: 15px;
    font-weight: 600;
  }

  h2:first-child {
    margin-top: 0;
  }

  p {
    margin: 0 0 8px;
  }

  .example {
    padding: 8px 12px;
    background: var(--fill);
    border-radius: 8px;
    font-size: 15px;
  }

  mark {
    color: inherit;
    background: var(--token);
    border-radius: 3px;
  }

  dl {
    margin: 0 0 8px;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 2px 0;
  }

  dt {
    color: var(--muted);
  }

  dd {
    display: flex;
    gap: 8px;
    margin: 0;
  }

  code {
    padding: 0 4px;
    font: inherit;
    background: var(--token);
    border-radius: 3px;
  }

  kbd {
    color: inherit;
    font-weight: 500;
  }

  .more {
    margin-top: 20px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
  }
</style>
