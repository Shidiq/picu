<script lang="ts">
  import { tick } from 'svelte'
  import Composer from './lib/Composer.svelte'
  import Details from './lib/Details.svelte'
  import Editor from './lib/Editor.svelte'
  import Icon, { type IconName } from './lib/Icon.svelte'
  import Keys from './lib/Keys.svelte'
  import Picker, { type Option } from './lib/Picker.svelte'
  import Row from './lib/Row.svelte'
  import Settings from './lib/Settings.svelte'
  import Shortcut from './lib/Shortcut.svelte'
  import Tutorial from './lib/Tutorial.svelte'
  import {
    calendar,
    call,
    follow,
    loginItem,
    native,
    openInNotion,
    shortcut,
    todoist,
    type Added,
    type Command,
    type Completed,
    type Details as SyncDetails,
    type Parsed,
    type Sidebar,
    type Status,
    type Task,
    type View,
  } from './lib/backend.ts'
  import { addDays, daysBetween, label, longLabel, nextMonday } from './lib/dates.ts'

  type Dialog =
    | { kind: 'palette' }
    | { kind: 'date'; tasks: Task[] }
    | { kind: 'project'; task: Task }
    | { kind: 'edit'; task: Task }
    | { kind: 'details'; details: SyncDetails }
    | { kind: 'shortcut' }
    | { kind: 'settings' | 'tutorial' | 'keys' }

  const VIEWS = [
    { kind: 'inbox', name: 'Inbox' },
    { kind: 'today', name: 'Hari ini' },
    { kind: 'upcoming', name: 'Mendatang' },
    { kind: 'waiting', name: 'Menunggu' },
    { kind: 'all', name: 'Semua' },
    { kind: 'completed', name: 'Selesai' },
  ] as const
  const EMPTY: Record<View['kind'], string> = {
    inbox: 'Inbox kosong. Tekan A untuk menambah task.',
    today: 'Tidak ada task untuk hari ini. Tekan A untuk menambah.',
    upcoming: 'Tidak ada task dalam 7 hari ke depan',
    waiting: 'Tidak ada task yang sedang ditunggu',
    all: 'Tidak ada task aktif. Tekan A untuk menambah.',
    completed: 'Belum ada task yang selesai dalam 7 hari terakhir',
    project: 'Belum ada task aktif di sini. Tekan A untuk menambah.',
    search: 'Tidak ada task yang cocok. Coba kata lain, atau tekan Esc.',
  }
  const BATCH = 100

  let view = $state.raw<View>({ kind: 'today' })
  let rows = $state.raw<Task[]>([])
  let side = $state.raw<Sidebar | null>(null)
  let status = $state.raw<Status>({ state: 'synced' })
  /** Null while the Todoist mirror is off. */
  let mirror = $state.raw<Status | null>(null)
  /** Null while tasks are not sent to Calendar. */
  let agenda = $state.raw<Status | null>(null)
  let dialog = $state.raw<Dialog | null>(null)
  let toast = $state.raw<{ text: string; undo: boolean; error: boolean } | null>(null)
  let currentId = $state<string | null>(null)
  let query = $state('')
  let adding = $state(false)
  let limit = $state(BATCH)
  let atLogin = $state(false)
  /** Height of the bar the list scrolls under. */
  let top = $state(56)
  /** Chosen width. The CSS shows less of it when the window is too narrow. */
  let sidebar = $state(Number(localStorage.getItem('sidebar')) || 240)

  let list = $state<HTMLElement>()
  let composer = $state<Composer>()
  let search: HTMLInputElement
  let beforeSearch: View = { kind: 'today' }
  let toastTimer: ReturnType<typeof setTimeout>

  const today = $derived(side?.today ?? '')
  const projects = $derived(new Map(side?.projects.map((p) => [p.id, p])))
  const headingIcon = $derived<IconName>(
    view.kind === 'project' && projects.get(view.arg)?.area ? 'area' : view.kind,
  )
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
    else complete(task)
  }

  async function complete(task: Task) {
    try {
      const { next, unknown_rule } = await call<Completed>({ cmd: 'complete', id: task.id })
      const when = next?.date && [label(next.date, today), next.time].filter(Boolean).join(' ')
      const after = when
        ? `. Berikutnya ${when}`
        : unknown_rule
          ? `. Pengulangan “${task.repeats}” tidak dikenali, jadi task berikutnya tidak dibuat`
          : ''
      say(`Selesai: ${task.title}${after}`, { undo: true })
    } catch (error) {
      say(String(error), { error: true })
    }
    await load()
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

  function startAdding() {
    if (adding) composer?.focus()
    adding = true
  }

  function stopAdding() {
    adding = false
    tick().then(focusRow)
  }

  function added({ title, place }: Added) {
    say(`Ditambahkan ke ${place}: ${title}`, { undo: true })
    load()
  }

  async function toggleLogin() {
    try {
      atLogin = await loginItem(!atLogin)
      say(atLogin ? 'Picu akan terbuka saat login, hanya di menu bar' : 'Picu tidak lagi terbuka saat login')
    } catch (error) {
      say(String(error), { error: true })
    }
  }

  async function toggleTodoist() {
    try {
      mirror = await todoist(!mirror)
      say(
        mirror
          ? 'Task Hari ini dikirim ke Todoist. Centang di sana menyelesaikan task di sini'
          : 'Sinkronisasi Todoist dimatikan. Item yang sudah ada di sana dibiarkan',
      )
    } catch (error) {
      say(String(error), { error: true })
    }
  }

  async function toggleCalendar() {
    try {
      agenda = await calendar(!agenda)
      say(
        agenda
          ? 'Task bertanggal akan ditulis ke Calendar'
          : 'Penulisan ke Calendar dimatikan. Acara yang sudah ada di sana dibiarkan',
      )
    } catch (error) {
      say(String(error), { error: true })
    }
  }

  async function showDetails() {
    dialog = { kind: 'details', details: await call<SyncDetails>({ cmd: 'details' }) }
  }

  async function closeDialog() {
    dialog = null
    await tick()
    if (!dialog && document.activeElement === document.body) focusRow()
  }

  function showDialog(kind: 'settings' | 'tutorial' | 'keys') {
    // The edit form may hold unsaved changes.
    if (dialog?.kind !== 'edit') dialog = { kind }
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

  const typedDate = (tasks: Task[]) => async (text: string): Promise<Option | null> => {
    const { title, date, time, recurrence } = await call<Parsed>({ cmd: 'parse', text, ignored: [], caret: 0 })
    if (title || !date || recurrence) return null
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
      { label: 'Pengaturan', hint: '⌘,', run: () => showDialog('settings') },
      { label: 'Buka Picu saat login', hint: atLogin ? 'aktif' : 'nonaktif', run: toggleLogin },
      ...(native
        ? [
            { label: 'Kirim Hari ini ke Todoist', hint: mirror ? 'aktif' : 'nonaktif', run: toggleTodoist },
            { label: 'Kirim task ke Calendar', hint: agenda ? 'aktif' : 'nonaktif', run: toggleCalendar },
          ]
        : []),
      { label: 'Tutorial', run: () => showDialog('tutorial') },
      { label: 'Daftar pintasan keyboard', hint: '⌘/', run: () => showDialog('keys') },
      { label: 'Ubah pintasan Quick Add', run: () => (dialog = { kind: 'shortcut' }) },
      ...(side?.projects ?? []).map((p) => ({
        label: p.name,
        hint: p.area ? 'area' : 'proyek',
        run: () => void show({ kind: 'project', arg: p.id }),
      })),
    ]
  }

  function onkeydown(event: KeyboardEvent) {
    if (dialog) return
    const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement
    if (event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
      if (event.key === 'k') dialog = { kind: 'palette' }
      else if (event.key === 'z' && !native) undoFocused() // the app menu handles it natively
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

  $effect(() => document.documentElement.style.setProperty('--sidebar-chosen', `${sidebar}px`))

  /** Keeps 360px for the list, like `--sidebar` in app.css. */
  function resize(width: number) {
    sidebar = Math.round(Math.max(180, Math.min(width, innerWidth - 360)))
    localStorage.setItem('sidebar', String(sidebar))
  }

  function onresizekey(event: KeyboardEvent & { currentTarget: HTMLElement }) {
    const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key]
    if (!step) return
    event.preventDefault()
    resize(event.currentTarget.parentElement!.offsetWidth + step)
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
        return status.count ? `${status.count} menunggu` : 'Menyinkronkan'
      case 'offline':
        return status.count ? `Offline, ${status.count} menunggu` : 'Offline'
      case 'failed':
        return `Gagal: ${status.reason}`
    }
  }

  const statusIcon = (state: Status['state']): IconName => (state === 'pending' ? 'repeat' : state)

  const isOpen = (kind: View['kind'], arg?: string) =>
    view.kind === kind && (arg === undefined || ('arg' in view && view.arg === arg))

  /**
   * Cmd+Z undoes typing while a field has focus, and the last task change otherwise.
   * Right after adding a task the field is empty and the toast offers to undo the task.
   */
  function undoFocused() {
    const field = document.activeElement
    const isField = field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement
    if (isField && (field.value || !toast?.undo)) document.execCommand('undo')
    else if (!dialog) undo()
  }

  follow(
    (next) => (status = next),
    (next) => (mirror = next),
    (next) => (agenda = next),
    load,
    undoFocused,
    showDialog,
  )
  load()
  loginItem().then((on) => (atLogin = on))
  // Says so when another app already holds the Quick Add shortcut.
  shortcut().catch((error) => say(String(error), { error: true }))
</script>

<svelte:window {onkeydown} onfocus={load} />

{#snippet service(name: string, status: Status)}
  <span class={['service', { failed: status.state === 'failed' }]}>
    <Icon name={statusIcon(status.state)} />
    <span>{name}</span>
    <span class="name state" title={statusText(status)}>{statusText(status)}</span>
  </span>
{/snippet}

{#snippet group(name: string, area: boolean)}
  {#if listed(area).length}
    <h2>{name}</h2>
    {#each listed(area) as project (project.id)}
      <button
        class="nav"
        aria-current={isOpen('project', project.id) ? 'page' : undefined}
        onclick={() => show({ kind: 'project', arg: project.id })}
      >
        <Icon name={area ? 'area' : 'project'} />
        <span class="name">{project.name}</span>
        {#if project.count}<span class="count">{project.count}</span>{/if}
      </button>
    {/each}
  {/if}
{/snippet}

<div class="app">
  <aside>
    <div class="drag" data-tauri-drag-region></div>
    <div class="search">
      <Icon name="search" />
      <input
        type="search"
        aria-label="Cari task"
        placeholder="Cari"
        autocomplete="off"
        spellcheck="false"
        bind:this={search}
        bind:value={query}
        oninput={onsearch}
        onkeydown={onsearchkey}
      />
      <kbd>/</kbd>
    </div>
    <nav aria-label="Daftar">
      {#each VIEWS as item (item.kind)}
        <button
          class="nav"
          aria-current={isOpen(item.kind) ? 'page' : undefined}
          onclick={() => show({ kind: item.kind })}
        >
          <Icon name={item.kind} />
          <span class="name">{item.name}</span>
          {#if item.kind !== 'completed' && side?.counts[item.kind]}
            <span class="count">{side.counts[item.kind]}</span>
          {/if}
        </button>
      {/each}
      {@render group('Area', true)}
      {@render group('Proyek', false)}
    </nav>
    <div class="services">
      <button class="sync" onclick={showDetails}>
        {@render service('Notion', status)}
        {#if mirror}{@render service('Todoist', mirror)}{/if}
        {#if agenda}{@render service('Calendar', agenda)}{/if}
      </button>
    </div>
    <!-- A focusable separator is a widget in ARIA; Svelte only knows the static kind. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="resize"
      role="separator"
      aria-orientation="vertical"
      aria-label="Lebar sidebar"
      aria-valuenow={sidebar}
      aria-valuemin={180}
      tabindex="0"
      onpointerdown={(event) => {
        if (event.button !== 0) return
        event.preventDefault()
        event.currentTarget.setPointerCapture(event.pointerId)
      }}
      onpointermove={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) resize(event.clientX)
      }}
      onkeydown={onresizekey}
    ></div>
  </aside>

  <main>
    <div class="top" bind:offsetHeight={top}>
      <header data-tauri-drag-region>
        <Icon name={headingIcon} size={24} />
        <h1>{heading}</h1>
        <button class="add-button" onclick={startAdding}><Icon name="add" /> Tambah task <kbd>A</kbd></button>
      </header>
      {#if adding}
        <div class="add">
          <Composer
            bind:this={composer}
            {view}
            {today}
            onadded={added}
            onclose={stopAdding}
            onerror={(message) => say(message, { error: true })}
          />
        </div>
      {/if}
    </div>
    <div class="list" bind:this={list} style:padding-top="{top + 6}px" style:scroll-padding-top="{top + 6}px">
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
              dated={view.kind === 'upcoming' || (view.kind === 'today' && task.date === today)}
              within={view.kind === 'project' ? view.arg : null}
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
        <div class="empty">
          <Icon name={view.kind} size={36} />
          <p>{EMPTY[view.kind]}</p>
        </div>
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
    placeholder="Pilih, atau ketik jumat jam 14, 25 des, 3 hari lagi"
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
    priorities={side?.priorities ?? []}
    {projects}
    subtasks={side?.subtasks ?? false}
    tags={side?.tags ?? []}
    onsave={(command) => run(command, 'Perubahan disimpan')}
    onchange={load}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'details'}
  <Details
    details={dialog.details}
    {status}
    {mirror}
    {agenda}
    {today}
    projects={side?.projects ?? []}
    onretry={() => run({ cmd: 'retry' }).then(closeDialog)}
    ondrop={(id) => run({ cmd: 'drop_failed', id }).then(showDetails)}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'settings'}
  <Settings
    {atLogin}
    {mirror}
    {agenda}
    onlogin={toggleLogin}
    ontodoist={toggleTodoist}
    oncalendar={toggleCalendar}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'shortcut'}
  <Shortcut onsaved={(keys) => say(`Pintasan Quick Add: ${keys}`)} onclose={closeDialog} />
{:else if dialog?.kind === 'tutorial'}
  <Tutorial onclose={closeDialog} />
{:else if dialog?.kind === 'keys'}
  <Keys onclose={closeDialog} />
{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: var(--sidebar) 1fr;
    height: 100%;
  }

  aside {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 0 12px 8px;
    background: var(--side);
    border-right: 1px solid var(--line);
  }

  .drag {
    /* Room for the window buttons. */
    flex: none;
    height: 52px;
  }

  .resize {
    position: absolute;
    z-index: 2;
    top: 0;
    right: -4px;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
  }

  nav {
    flex: 1;
    min-height: 0;
    margin-top: 12px;
    overflow-y: auto;
  }

  .search {
    position: relative;
    color: var(--muted);
  }

  .search > :global(svg) {
    position: absolute;
    top: 8px;
    left: 8px;
    pointer-events: none;
  }

  .search input {
    padding-left: 32px;
    color: var(--text);
    background: var(--open);
    appearance: none;
    -webkit-appearance: none;
  }

  .search kbd {
    position: absolute;
    top: 6px;
    right: 8px;
    pointer-events: none;
  }

  .search input:focus + kbd,
  .search input:not(:placeholder-shown) + kbd {
    display: none;
  }

  .nav,
  .service {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 28px;
    padding: 0 8px;
  }

  .nav,
  .sync {
    border-radius: 6px;
  }

  .nav > :global(svg) {
    color: var(--muted);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav:hover,
  .sync:hover {
    background: var(--hover);
  }

  .nav:active,
  .sync:active {
    background: var(--open);
  }

  .nav[aria-current] {
    background: var(--open);
    font-weight: 500;
  }

  .count {
    color: var(--muted);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--accent);
  }

  nav h2 {
    margin: 20px 8px 4px;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }

  .services {
    padding-top: 8px;
    border-top: 1px solid var(--line);
  }

  .sync {
    display: block;
    width: 100%;
    font-size: 12px;
  }

  .service {
    height: 24px;
  }

  .service > :global(svg),
  .state {
    color: var(--muted);
  }

  .state {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .failed > :global(svg),
  .failed .state {
    color: var(--high);
  }

  main {
    container-type: inline-size;
    position: relative;
    min-width: 0;
    min-height: 0;
  }

  .top {
    position: absolute;
    z-index: 1;
    top: 0;
    left: 0;
    right: 0;
  }

  /* The list fades out under the bar instead of ending at a line. */
  .top::before {
    content: '';
    position: absolute;
    z-index: -1;
    inset: 0 0 -6px;
    background: var(--glass);
    -webkit-backdrop-filter: blur(24px) saturate(1.6);
    backdrop-filter: blur(24px) saturate(1.6);
    -webkit-mask-image: linear-gradient(#000 calc(100% - 14px), transparent);
    mask-image: linear-gradient(#000 calc(100% - 14px), transparent);
    pointer-events: none;
  }

  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 32px 32px 12px;
  }

  h1 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: 24px;
    font-weight: 600;
    line-height: 32px;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  .add-button {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    height: 32px;
    margin-right: -8px;
    padding: 0 8px;
    color: var(--accent);
    border-radius: 8px;
  }

  .add-button:hover {
    background: var(--hover);
  }

  .add-button:active {
    background: var(--open);
  }

  /* The new task lies on the list like a card. */
  .add {
    margin: 0 24px 12px;
    padding: 4px 4px 12px;
    background: var(--sheet);
    border-radius: 12px;
    box-shadow: var(--card);
  }

  .list {
    height: 100%;
    padding: 0 24px 64px;
    overflow-y: auto;
  }

  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 8px 4px;
    padding: 0 0 4px;
    border-bottom: 1px solid var(--line);
  }

  ul + .section {
    margin-top: 24px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .section button {
    padding: 2px 8px;
    margin-right: -8px;
    color: var(--muted);
    font-size: 12px;
    border-radius: 6px;
  }

  .section button:hover {
    background: var(--hover);
  }

  .section button:active {
    background: var(--open);
  }

  .empty {
    display: grid;
    justify-items: center;
    gap: 12px;
    margin: 18vh 24px 0;
    color: var(--muted);
    text-align: center;
  }

  .empty p {
    max-width: 34ch;
    margin: 0;
  }

  .toast {
    position: fixed;
    bottom: 16px;
    left: var(--sidebar);
    right: 0;
    display: flex;
    justify-content: center;
    pointer-events: none;
  }

  .toast > div {
    display: flex;
    gap: 16px;
    max-width: 80%;
    padding: 8px 16px;
    color: var(--bg);
    background: var(--text);
    border-radius: 12px;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.16);
    pointer-events: auto;
    animation: rise 150ms var(--ease);
  }

  /* Starts visible, like every animation here. */
  @keyframes rise {
    from {
      transform: translateY(8px);
    }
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
    font-weight: 500;
  }

  .toast kbd {
    color: inherit;
  }

  @container (max-width: 520px) {
    header {
      padding-inline: 16px;
    }

    .list {
      padding-inline: 8px;
    }

    .add {
      margin-inline: 8px;
    }
  }
</style>
