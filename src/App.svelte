<script lang="ts">
  import { tick } from 'svelte'
  import Details from './lib/Details.svelte'
  import Editor from './lib/Editor.svelte'
  import Picker, { type Option } from './lib/Picker.svelte'
  import Row from './lib/Row.svelte'
  import {
    call,
    follow,
    native,
    openInNotion,
    type Command,
    type Details as SyncDetails,
    type Sidebar,
    type Status,
    type Task,
    type View,
  } from './lib/backend.ts'
  import { addDays, daysBetween, label, longLabel, nextMonday, parseDate } from './lib/dates.ts'

  type Dialog =
    | { kind: 'palette' }
    | { kind: 'date'; tasks: Task[] }
    | { kind: 'project'; task: Task }
    | { kind: 'edit'; task: Task }
    | { kind: 'details'; details: SyncDetails }

  const VIEWS = [
    { kind: 'inbox', name: 'Inbox' },
    { kind: 'today', name: 'Hari ini' },
    { kind: 'upcoming', name: 'Mendatang' },
    { kind: 'waiting', name: 'Menunggu' },
    { kind: 'completed', name: 'Selesai' },
  ] as const
  const EMPTY: Record<View['kind'], string> = {
    inbox: 'Inbox kosong. Tekan A untuk menambah task.',
    today: 'Tidak ada task untuk hari ini. Tekan A untuk menambah.',
    upcoming: 'Tidak ada task dalam 7 hari ke depan.',
    waiting: 'Tidak ada task yang sedang ditunggu.',
    completed: 'Belum ada task yang selesai dalam 7 hari terakhir.',
    project: 'Belum ada task aktif di sini. Tekan A untuk menambah.',
    search: 'Tidak ada task yang cocok. Coba kata lain, atau tekan Esc.',
  }
  const BATCH = 100

  let view = $state.raw<View>({ kind: 'today' })
  let rows = $state.raw<Task[]>([])
  let side = $state.raw<Sidebar | null>(null)
  let status = $state.raw<Status>({ state: 'synced' })
  let dialog = $state.raw<Dialog | null>(null)
  let toast = $state.raw<{ text: string; undo: boolean; error: boolean } | null>(null)
  let currentId = $state<string | null>(null)
  let query = $state('')
  let adding = $state(false)
  let draft = $state('')
  let limit = $state(BATCH)

  let list = $state<HTMLElement>()
  let search: HTMLInputElement
  let beforeSearch: View = { kind: 'today' }
  let toastTimer: ReturnType<typeof setTimeout>

  const today = $derived(side?.today ?? '')
  const projects = $derived(new Map(side?.projects.map((p) => [p.id, p])))
  const index = $derived(rows.findIndex((r) => r.id === currentId))
  const current = $derived(rows[index])
  const overdue = $derived(view.kind === 'today' ? rows.filter((r) => r.date && r.date < today) : [])
  const heading = $derived.by(() => {
    if (view.kind === 'project') return projects.get(view.arg)?.name ?? 'Proyek'
    if (view.kind === 'search') return 'Pencarian'
    return VIEWS.find((v) => v.kind === view.kind)?.name
  })
  const sections = $derived.by(() => {
    const shown = rows.slice(0, limit)
    if (view.kind === 'today' && overdue.length) {
      return [
        { name: 'Terlambat', rows: shown.filter((r) => r.date! < today) },
        { name: 'Hari ini', rows: shown.filter((r) => r.date! >= today) },
      ].filter((s) => s.rows.length)
    }
    if (view.kind === 'upcoming') {
      return [...Map.groupBy(shown, (r) => r.date!)].map(([date, rows]) => ({ name: longLabel(date), rows }))
    }
    return [{ name: '', rows: shown }]
  })

  // ---- data ------------------------------------------------------------------------

  let latest = 0
  /** The view being opened. `view` follows together with its rows, never before them. */
  let target: View = { kind: 'today' }

  /** Reloads the list and sidebar. A slower, older answer never replaces a newer one. */
  async function load() {
    const request = ++latest
    const next = target
    try {
      const [newRows, newSide] = await Promise.all([
        call<Task[]>({ cmd: 'view', view: next }),
        call<Sidebar>({ cmd: 'sidebar' }),
      ])
      if (request !== latest) return
      if (next !== view) {
        currentId = null
        limit = BATCH
        list?.scrollTo(0, 0)
      }
      const position = Math.max(index, 0)
      view = next
      rows = newRows
      side = newSide
      // When the current task leaves the list, the one that takes its place becomes current.
      if (!rows.some((r) => r.id === currentId)) {
        currentId = rows[Math.min(position, rows.length - 1)]?.id ?? null
      }
      await tick()
      if (!dialog && (document.activeElement === document.body || list?.contains(document.activeElement))) {
        focusRow()
      }
    } catch (error) {
      say(String(error), { error: true })
    }
  }

  async function run(command: Command, text?: string) {
    try {
      await call(command)
      if (text) say(text, { undo: true })
    } catch (error) {
      say(String(error), { error: true })
    }
    await load()
  }

  function say(text: string, { undo = false, error = false } = {}) {
    toast = { text, undo, error }
    clearTimeout(toastTimer)
    toastTimer = setTimeout(() => (toast = null), error ? 12_000 : 6_000)
  }

  // ---- navigation ------------------------------------------------------------------

  function focusRow() {
    const row = list?.querySelector<HTMLElement>('li.current')
    row?.focus({ preventScroll: true })
    row?.scrollIntoView({ block: 'nearest' })
  }

  async function select(id: string | undefined) {
    if (!id) return
    currentId = id
    const at = rows.findIndex((r) => r.id === id)
    if (at >= limit - 10) limit = at + BATCH
    await tick()
    focusRow()
  }

  async function show(next: View) {
    target = next
    adding = false
    if (next.kind !== 'search') {
      query = ''
      search.blur()
    }
    await load()
  }

  function onsearch() {
    if (view.kind !== 'search') beforeSearch = view
    if (query.trim()) show({ kind: 'search', arg: query })
    else show(beforeSearch).then(() => search.focus())
  }

  function onsearchkey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (view.kind === 'search') show(beforeSearch)
      else search.blur(), focusRow()
    } else if (event.key === 'ArrowDown' || (event.key === 'Enter' && !event.isComposing)) {
      select(rows[0]?.id)
    } else return
    event.preventDefault()
  }

  // ---- actions ---------------------------------------------------------------------

  function toggle(task: Task) {
    if (task.complete) run({ cmd: 'reopen', id: task.id }, `Dibuka lagi: ${task.title}`)
    else run({ cmd: 'complete', id: task.id }, `Selesai: ${task.title}`)
  }

  function prioritize(task: Task, rank: number) {
    const chosen = side?.priorities[rank]
    if (!chosen) return
    const priority = task.priority === chosen ? null : chosen
    run({ cmd: 'prioritize', id: task.id, priority }, `Prioritas ${priority ?? 'dihapus'}: ${task.title}`)
  }

  async function undo() {
    try {
      const label = await call<string | null>({ cmd: 'undo' })
      say(label ? `Diurungkan. ${label}` : 'Tidak ada yang bisa diurungkan')
    } catch (error) {
      say(String(error), { error: true })
    }
    await load()
  }

  function open(task: Task) {
    if (task.url) openInNotion(task.url).catch((error) => say(String(error), { error: true }))
    else say('Task ini belum terkirim ke Notion')
  }

  async function startAdding() {
    adding = true
    await tick()
    document.getElementById('draft')?.focus()
  }

  async function add(event: Event) {
    event.preventDefault()
    const title = draft.trim()
    if (!title) return
    draft = ''
    const lands = ['inbox', 'today', 'waiting', 'project'].includes(view.kind)
    await run({ cmd: 'add', title, view }, lands ? `Ditambahkan: ${title}` : `Ditambahkan ke Inbox: ${title}`)
  }

  async function showDetails() {
    dialog = { kind: 'details', details: await call<SyncDetails>({ cmd: 'details' }) }
  }

  async function closeDialog() {
    dialog = null
    await tick()
    if (!dialog && document.activeElement === document.body) focusRow()
  }

  function dateOptions(tasks: Task[]): Option[] {
    const to = (date: string | null, time: string | null = null) => () => {
      const what = tasks.length === 1 ? tasks[0]!.title : `${tasks.length} task`
      const when = date ? label(date, today) : 'tanpa tanggal'
      run({ cmd: 'reschedule', ids: tasks.map((t) => t.id), date, time }, `Dijadwalkan ${when}: ${what}`)
    }
    const option = (name: string, date: string): Option => ({ label: name, hint: longLabel(date), run: to(date) })
    return [
      option('Hari ini', today),
      option('Besok', addDays(today, 1)),
      option('Lusa', addDays(today, 2)),
      option('Senin depan', nextMonday(today)),
      option('Minggu depan', addDays(today, 7)),
      { label: 'Tanpa tanggal', run: to(null) },
    ]
  }

  const typedDate = (tasks: Task[]) => (text: string): Option | null => {
    const found = parseDate(text, today)
    if (!found) return null
    const { date, time } = found
    const when = [label(date, today), time].filter(Boolean).join(' ')
    const what = tasks.length === 1 ? tasks[0]!.title : `${tasks.length} task`
    return {
      label: `${longLabel(date)} ${date.slice(0, 4)}${time ? ` ${time}` : ''}`,
      run: () => run({ cmd: 'reschedule', ids: tasks.map((t) => t.id), date, time }, `Dijadwalkan ${when}: ${what}`),
    }
  }

  function projectOptions(task: Task): Option[] {
    const move = (id: string | null, name: string) => () =>
      run({ cmd: 'move', id: task.id, project: id }, `Dipindahkan ke ${name}: ${task.title}`)
    const open = side?.projects.filter((p) => !p.complete) ?? []
    return [
      { label: 'Inbox', hint: 'tanpa proyek', run: move(null, 'Inbox') },
      ...open.map((p) => ({ label: p.name, hint: p.area ? 'area' : 'proyek', run: move(p.id, p.name) })),
    ]
  }

  function commands(): Option[] {
    const task = current
    const onTask: Option[] = task
      ? [
          { label: task.complete ? 'Buka lagi task ini' : 'Selesaikan task ini', hint: 'X', run: () => toggle(task) },
          { label: 'Edit task ini', hint: 'E', run: () => (dialog = { kind: 'edit', task }) },
          { label: 'Jadwalkan ulang task ini', hint: 'T', run: () => (dialog = { kind: 'date', tasks: [task] }) },
          { label: 'Pindahkan task ini', hint: 'M', run: () => (dialog = { kind: 'project', task }) },
          { label: 'Buka task ini di Notion', hint: '⌘O', run: () => open(task) },
        ]
      : []
    return [
      { label: 'Tambah task', hint: 'A', run: startAdding },
      ...VIEWS.map((v) => ({ label: `Buka ${v.name}`, run: () => void show({ kind: v.kind }) })),
      ...onTask,
      ...(overdue.length
        ? [{ label: 'Jadwalkan ulang semua yang terlambat', hint: '⇧T', run: () => (dialog = { kind: 'date', tasks: overdue }) }]
        : []),
      { label: 'Urungkan', hint: '⌘Z', run: undo },
      { label: 'Cari', hint: '/', run: () => search.focus() },
      { label: 'Sinkronkan sekarang', run: () => void run({ cmd: 'refresh' }) },
      { label: 'Status sinkronisasi dan konflik', run: showDetails },
      ...(side?.projects ?? []).map((p) => ({
        label: p.name,
        hint: p.area ? 'area' : 'proyek',
        run: () => void show({ kind: 'project', arg: p.id }),
      })),
    ]
  }

  function onkeydown(event: KeyboardEvent) {
    if (dialog) return
    const typing = event.target instanceof HTMLInputElement
    if (event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
      if (event.key === 'k') dialog = { kind: 'palette' }
      else if (event.key === 'z' && !typing && !native) undo() // the app menu handles it natively
      else if (event.key === 'o' && current) open(current)
      else return
      event.preventDefault()
      return
    }
    if (typing || event.metaKey || event.ctrlKey || event.altKey) return

    const task = current
    const onButton = event.target instanceof HTMLButtonElement
    switch (event.key) {
      case 'ArrowDown':
      case 'j':
        select(rows[Math.min(index + 1, rows.length - 1)]?.id)
        break
      case 'ArrowUp':
      case 'k':
        select(rows[Math.max(index - 1, 0)]?.id)
        break
      case '/':
        search.focus()
        search.select()
        break
      case 'a':
        startAdding()
        break
      case 'T':
        if (overdue.length) dialog = { kind: 'date', tasks: overdue }
        break
      case 'Escape':
        if (view.kind !== 'search') return
        show(beforeSearch)
        break
      case 'x':
        if (task) toggle(task)
        break
      case 'Enter':
        if (onButton) return
        if (task) dialog = { kind: 'edit', task }
        break
      case 'e':
        if (task) dialog = { kind: 'edit', task }
        break
      case 't':
        if (task) dialog = { kind: 'date', tasks: [task] }
        break
      case 'm':
        if (task) dialog = { kind: 'project', task }
        break
      case '1':
      case '2':
      case '3':
        if (task) prioritize(task, Number(event.key) - 1)
        break
      default:
        return
    }
    event.preventDefault()
  }

  /** Renders the next batch when the end of a long list comes into view. */
  function more(sentinel: HTMLElement) {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) limit += BATCH
    })
    observer.observe(sentinel)
    return () => observer.disconnect()
  }

  const listed = (area: boolean) =>
    side?.projects.filter((p) => p.area === area && (!p.complete || p.count)) ?? []

  function statusText(status: Status): string {
    switch (status.state) {
      case 'synced':
        return 'Tersinkron'
      case 'pending':
        return `${status.count} menunggu`
      case 'offline':
        return status.count ? `Offline, ${status.count} menunggu` : 'Offline'
      case 'failed':
        return `Gagal: ${status.reason}`
    }
  }

  const isOpen = (kind: View['kind'], arg?: string) =>
    view.kind === kind && (arg === undefined || ('arg' in view && view.arg === arg))

    /** Cmd+Z undoes typing while a field has focus, and the last task change otherwise. */
  function undoFocused() {
    const field = document.activeElement
    if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) document.execCommand('undo')
    else if (!dialog) undo()
  }

  follow((next) => (status = next), load, undoFocused)
  load()
</script>

<svelte:window {onkeydown} onfocus={load} />

{#snippet group(name: string, area: boolean)}
  {#if listed(area).length}
    <h2>{name}</h2>
    {#each listed(area) as project (project.id)}
      <button
        class="nav"
        aria-current={isOpen('project', project.id) ? 'page' : undefined}
        onclick={() => show({ kind: 'project', arg: project.id })}
      >
        <span>{project.name}</span>
        {#if project.count}<span class="count">{project.count}</span>{/if}
      </button>
    {/each}
  {/if}
{/snippet}

<div class="app">
  <aside>
    <div class="drag" data-tauri-drag-region></div>
    <input
      type="search"
      aria-label="Cari task"
      placeholder="Cari ( / )"
      autocomplete="off"
      spellcheck="false"
      bind:this={search}
      bind:value={query}
      oninput={onsearch}
      onkeydown={onsearchkey}
    />
    <nav aria-label="Daftar">
      {#each VIEWS as item (item.kind)}
        <button
          class="nav"
          aria-current={isOpen(item.kind) ? 'page' : undefined}
          onclick={() => show({ kind: item.kind })}
        >
          <span>{item.name}</span>
          {#if item.kind !== 'completed' && side?.counts[item.kind]}
            <span class="count">{side.counts[item.kind]}</span>
          {/if}
        </button>
      {/each}
      {@render group('Area', true)}
      {@render group('Proyek', false)}
    </nav>
    <button class={['sync', { failed: status.state === 'failed' }]} onclick={showDetails}>
      {statusText(status)}
    </button>
  </aside>

  <main>
    <header data-tauri-drag-region>
      <h1>{heading}</h1>
      <button class="button" onclick={startAdding}>Tambah task <kbd>A</kbd></button>
    </header>
    {#if adding}
      <form onsubmit={add}>
        <input
          id="draft"
          type="text"
          aria-label="Judul task baru"
          placeholder="Judul task baru. Enter menyimpan, Esc menutup."
          autocomplete="off"
          bind:value={draft}
          onkeydown={(event) => {
            if (event.key !== 'Escape') return
            adding = false
            tick().then(focusRow)
          }}
        />
      </form>
    {/if}
    <div class="list" bind:this={list}>
      {#each sections as section (section.name)}
        {#if section.name}
          <div class="section">
            <h2>{section.name}</h2>
            {#if section.name === 'Terlambat'}
              <button onclick={() => (dialog = { kind: 'date', tasks: overdue })}>
                Jadwalkan ulang semua <kbd>⇧T</kbd>
              </button>
            {/if}
          </div>
        {/if}
        <ul aria-label={section.name || heading}>
          {#each section.rows as task (task.id)}
            <Row
              {task}
              {today}
              {projects}
              priorities={side?.priorities ?? []}
              current={task.id === currentId}
              ontoggle={() => toggle(task)}
              onselect={() => select(task.id)}
              onedit={() => (dialog = { kind: 'edit', task })}
            />
          {/each}
        </ul>
      {/each}
      {#if rows.length > limit}
        {#key limit}<div {@attach more}></div>{/key}
      {:else if side && !rows.length}
        <p class="empty">{EMPTY[view.kind]}</p>
      {/if}
    </div>
  </main>
</div>

<div class="toast" role="status">
  {#if toast}
    <div class={{ error: toast.error }}>
      <span>{toast.text}</span>
      {#if toast.undo}<button onclick={undo}>Urungkan <kbd>⌘Z</kbd></button>{/if}
    </div>
  {/if}
</div>

{#if dialog?.kind === 'palette'}
  <Picker title="Perintah" placeholder="Ketik perintah, proyek, atau area" options={commands()} onclose={closeDialog} />
{:else if dialog?.kind === 'date'}
  <Picker
    title={dialog.tasks.length > 1 ? `Jadwalkan ulang ${dialog.tasks.length} task` : 'Jadwalkan ulang'}
    placeholder="Pilih, atau ketik 25/12 atau 25 des 14.00"
    options={dateOptions(dialog.tasks)}
    typed={typedDate(dialog.tasks)}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'project'}
  <Picker title="Pindahkan ke" placeholder="Cari proyek atau area" options={projectOptions(dialog.task)} onclose={closeDialog} />
{:else if dialog?.kind === 'edit'}
  <Editor
    task={dialog.task}
    statuses={side?.statuses ?? []}
    tags={side?.tags ?? []}
    onsave={(command) => run(command, 'Perubahan disimpan')}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'details'}
  <Details
    details={dialog.details}
    {status}
    {today}
    projects={side?.projects ?? []}
    onretry={() => run({ cmd: 'retry' }).then(closeDialog)}
    ondrop={(id) => run({ cmd: 'drop_failed', id }).then(showDetails)}
    onclose={closeDialog}
  />
{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: 220px 1fr;
    height: 100%;
  }

  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0 10px 10px;
    background: var(--side);
    border-right: 1px solid var(--line);
  }

  .drag {
    /* Room for the window buttons. */
    flex: none;
    height: 40px;
  }

  nav {
    flex: 1;
    min-height: 0;
    margin: 10px 0;
    overflow-y: auto;
  }

  .nav {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    padding: 5px 8px;
    border-radius: 6px;
  }

  .nav span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav:hover {
    background: var(--hover);
  }

  .nav[aria-current] {
    color: var(--accent);
    background: var(--hover);
    font-weight: 600;
  }

  .count {
    color: var(--muted);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  h2 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }

  nav h2 {
    margin: 14px 8px 4px;
  }

  .sync {
    padding: 5px 8px;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
    border-radius: 6px;
  }

  .sync:hover {
    background: var(--hover);
  }

  .failed {
    color: var(--high);
  }

  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 20px 10px;
  }

  h1 {
    margin: 0;
    overflow: hidden;
    font-size: 20px;
    line-height: 1.3;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  header button {
    flex: none;
  }

  form {
    padding: 0 20px 10px;
  }

  .list {
    flex: 1;
    min-height: 0;
    padding: 0 10px 64px;
    overflow-y: auto;
  }

  .section {
    display: flex;
    justify-content: space-between;
    padding: 12px 10px 6px;
    font-size: 12px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .empty {
    margin: 24px 10px;
    color: var(--muted);
  }

  .toast {
    position: fixed;
    bottom: 16px;
    left: 220px;
    right: 0;
    display: flex;
    justify-content: center;
    pointer-events: none;
  }

  .toast > div {
    display: flex;
    gap: 16px;
    max-width: 80%;
    padding: 8px 14px;
    color: var(--bg);
    background: var(--text);
    border-radius: 6px;
    pointer-events: auto;
    animation: appear 120ms ease-out;
  }

  .toast span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .toast .error span {
    white-space: normal;
  }

  .toast button {
    flex: none;
    font-weight: 600;
  }

  .toast kbd {
    color: inherit;
  }

  @keyframes appear {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast > div {
      animation: none;
    }
  }
</style>
