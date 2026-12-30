<script lang="ts">
  import type { Conflict, Details, Project, Status } from './backend.ts'
  import { label, rangeLabel } from './dates.ts'

  let {
    details,
    status,
    mirror,
    agenda,
    kuliah,
    projects,
    today,
    onretry,
    ondrop,
    ondroplecture,
    onclose,
  }: {
    details: Details
    status: Status
    /** Null while the Todoist mirror is off. */
    mirror: Status | null
    /** Null while tasks are not sent to Calendar. */
    agenda: Status | null
    /** Null while the lectures are off. */
    kuliah: Status | null
    projects: Project[]
    today: string
    onretry: () => void
    ondrop: (id: string) => void
    ondroplecture: (id: string) => void
    onclose: () => void
  } = $props()

  const FIELDS: Record<string, string> = {
    title: 'Judul', status: 'Status', done: 'Done', due: 'Due Date', priority: 'Prioritas',
    projects: 'Project', tags: 'Tags', note: 'Catatan', recurrence: 'Recurrence', parent: 'Parent task',
    topic: 'Topik', mode: 'Mode', assignment: 'Ada Tugas',
  }

  let confirming = $state('')
  let dialog: HTMLDialogElement
  $effect(() => dialog.showModal())

  function show(value: unknown): string {
    if (value === null || value === '' || (Array.isArray(value) && !value.length)) return 'kosong'
    if (typeof value === 'boolean') return value ? 'dicentang' : 'tidak dicentang'
    if (Array.isArray(value)) return value.map((v) => projects.find((p) => p.id === v)?.name ?? v).join(', ')
    if (typeof value === 'object') {
      const { start, end } = value as { start: string; end: string | null }
      if (!start.includes('T')) return end && end > start ? rangeLabel(start, end, today) : label(start, today)
      const at = (time: string) => new Date(time).toLocaleString('id-ID', { dateStyle: 'medium', timeStyle: 'short' })
      return end ? `${at(start)} – ${at(end)}` : at(start)
    }
    return String(value)
  }

  const conflicts = $derived.by((): Conflict[] => {
    const all = [...details.conflicts, ...(details.lectures?.conflicts ?? [])]
    return all.sort((a, b) => b.at - a.at)
  })

  function dropLecture(id: string) {
    if (confirming === id) ondroplecture(id)
    else confirming = id
  }

  function drop(problem: Details['problems'][number]) {
    if (problem.is_new && confirming !== problem.task_id) confirming = problem.task_id
    else ondrop(problem.task_id)
  }
</script>

<dialog bind:this={dialog} {onclose} aria-label="Sinkronisasi">
  <div class="body">
    {#if status.state === 'failed'}
      <p class="reason">{status.reason}</p>
    {:else if status.state === 'offline'}
      <p>Tidak ada koneksi ke Notion. Perubahan tersimpan di Mac ini dan dikirim saat koneksi kembali.</p>
    {:else if status.state === 'pending'}
      <p>{status.count} tugas sedang menunggu dikirim ke Notion.</p>
    {:else}
      <p>Semua perubahan sudah ada di Notion.</p>
    {/if}

    {#if details.problems.length}
      <h2>Ditolak Notion</h2>
      <ul>
        {#each details.problems as problem (problem.task_id)}
          <li>
            <div><strong>{problem.title}</strong><br />{problem.reason}</div>
            <button class="button" onclick={() => drop(problem)}>
              {#if !problem.is_new}Buang perubahan{:else if confirming === problem.task_id}Yakin hapus?{:else}Hapus tugas{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if mirror}
      <h2>Todoist</h2>
      {#if mirror.state === 'failed'}
        <p class="reason">{mirror.reason}</p>
      {:else if mirror.state === 'offline'}
        <p>Tidak ada koneksi ke Todoist. Tugas Hari ini dikirim saat koneksi kembali.</p>
      {:else if mirror.state === 'pending'}
        <p>Tugas Hari ini sedang disamakan dengan Todoist.</p>
      {:else}
        <p>Tugas Hari ini sudah sama di Todoist.</p>
      {/if}
    {/if}

    {#if agenda}
      <h2>Google Calendar</h2>
      {#if agenda.state === 'failed'}
        <p class="reason">{agenda.reason}</p>
      {:else if agenda.state === 'synced'}
        <p>Tugas bertanggal sudah ditulis ke Calendar di Mac ini. macOS yang meneruskannya ke perangkat lain.</p>
      {:else}
        <p>Tugas bertanggal sedang ditulis ke Calendar.</p>
      {/if}
    {/if}

    {#if kuliah}
      <h2>Kuliah</h2>
      {#if details.lectures?.error}
        <p class="reason">Status kuliah tidak bisa dibaca: {details.lectures.error}</p>
      {:else if kuliah.state === 'failed'}
        <p class="reason">{kuliah.reason}</p>
      {:else if kuliah.state === 'offline'}
        <p>Tidak ada koneksi ke Notion. Catatan kuliah tersimpan di Mac ini dan dikirim saat koneksi kembali.</p>
      {:else if kuliah.state === 'pending'}
        <p>{kuliah.count ? `${kuliah.count} pertemuan menunggu dikirim ke Notion.` : 'Pertemuan sedang diambil dari Notion.'}</p>
      {:else}
        <p>Semua catatan kuliah sudah ada di Notion.</p>
      {/if}
      {#if details.lectures?.problems.length}
        <ul>
          {#each details.lectures.problems as problem (problem.id)}
            <li>
              <div>
                <strong>{problem.title}</strong><br />{problem.reason}
                {#each Object.entries(problem.changes) as [field, value] (field)}
                  <br />{FIELDS[field] ?? field}: <span class="value">{show(value)}</span>
                {/each}
              </div>
              <button class="button" onclick={() => dropLecture(problem.id)}>
                {confirming === problem.id ? 'Yakin buang?' : 'Buang perubahan'}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}

    <h2>Konflik</h2>
    {#if conflicts.length}
      <ul>
        {#each conflicts as conflict (conflict)}
          <li>
            <div>
              <strong>{conflict.title}</strong>, {FIELDS[conflict.field] ?? conflict.field}<br />
              Dipakai: {show(conflict.kept)}<br />
              Nilai Notion yang tertimpa: {show(conflict.overwritten)}
            </div>
            <time>{new Date(conflict.at).toLocaleString('id-ID', { dateStyle: 'medium', timeStyle: 'short' })}</time>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted">Belum ada nilai Notion yang tertimpa oleh perubahan dari Mac ini.</p>
    {/if}
  </div>
  <footer>
    <button class="button" onclick={onretry}>Coba lagi</button>
    <button class="button primary" onclick={onclose}>Tutup</button>
  </footer>
</dialog>

<style>
  .body {
    padding: 16px 16px 0;
    max-height: calc(100vh - 220px);
    overflow-y: auto;
    user-select: text;
    -webkit-user-select: text;
  }

  p {
    margin: 0;
  }

  h2 {
    margin: 16px 0 4px;
    font-size: inherit;
    font-weight: 600;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    align-items: start;
    gap: 16px;
    padding: 8px 0;
    border-top: 1px solid var(--line);
  }

  li div {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  li button,
  time {
    flex: none;
  }

  .reason {
    color: var(--danger);
  }

  .value {
    white-space: pre-line;
  }

  .muted,
  time {
    color: var(--muted);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 16px;
  }
</style>
