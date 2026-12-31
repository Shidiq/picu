<script lang="ts">
  import { tick } from 'svelte'
  import { MediaQuery } from 'svelte/reactivity'
  import Areas from './lib/Areas.svelte'
  import Board from './lib/Board.svelte'
  import Composer from './lib/Composer.svelte'
  import Details from './lib/Details.svelte'
  import Editor from './lib/Editor.svelte'
  import Icon, { type IconName } from './lib/Icon.svelte'
  import Keys from './lib/Keys.svelte'
  import LectureEditor from './lib/LectureEditor.svelte'
  import Lectures from './lib/Lectures.svelte'
  import Month from './lib/Month.svelte'
  import Picker, { type Option } from './lib/Picker.svelte'
  import Projects from './lib/Projects.svelte'
  import Pull from './lib/Pull.svelte'
  import Row from './lib/Row.svelte'
  import Settings from './lib/Settings.svelte'
  import Shortcut from './lib/Shortcut.svelte'
  import SidebarPanel from './lib/Sidebar.svelte'
  import Toolbar from './lib/Toolbar.svelte'
  import Tutorial from './lib/Tutorial.svelte'
  import {
    calendar,
    call,
    follow,
    HELD,
    lectures,
    loginItem,
    native,
    openInNotion,
    shortcut,
    sync,
    todoist,
    type Added,
    type Command,
    type Completed,
    type Details as SyncDetails,
    type Lecture,
    type LecturePage,
    type Page,
    type Parsed,
    type Project,
    type Sidebar,
    type Status,
    type Task,
    type View,
  } from './lib/backend.ts'
  import { addDays, daysBetween, label, longLabel, nextMonday, shortLabel } from './lib/dates.ts'
  import { arrange, columns, deadline, DONE, dueLabel, hues, listed, NO_FILTER, type Filter, type Layout, type Sort } from './lib/list.ts'

  type Dialog =
    | { kind: 'palette' }
    | { kind: 'date'; tasks: Task[] }
    | { kind: 'project'; task: Task }
    | { kind: 'edit'; task: Task }
    | { kind: 'lecture'; lecture: Lecture }
    | { kind: 'details'; details: SyncDetails }
    | { kind: 'shortcut' }
    | { kind: 'settings' | 'tutorial' | 'keys' }

  const isTasks = (page: Page): page is View => page.kind !== 'areas' && page.kind !== 'projects' && page.kind !== 'lectures'

  const VIEWS = [
    { kind: 'inbox', name: 'Inbox' },
    { kind: 'today', name: 'Hari ini' },
    { kind: 'upcoming', name: 'Mendatang' },
    { kind: 'waiting', name: 'Menunggu' },
    { kind: 'all', name: 'Semua' },
    { kind: 'completed', name: 'Selesai' },
  ] as const
  const LAYOUTS = [
    { kind: 'list', name: 'Daftar', icon: 'all' },
    { kind: 'board', name: 'Kanban', icon: 'board' },
    { kind: 'calendar', name: 'Kalender', icon: 'calendar' },
  ] as const
  /** What an empty list says, and why it is empty. */
  const EMPTY: Record<View['kind'], [string, string]> = {
    inbox: ['Inbox kosong', 'Tugas baru tanpa proyek masuk ke sini.'],
    today: ['Tidak ada tugas untuk hari ini', 'Tugas bertanggal hari ini atau yang terlambat muncul di sini.'],
    upcoming: ['Tujuh hari ke depan kosong', 'Beri tanggal pada tugas untuk melihatnya di sini.'],
    waiting: ['Tidak ada yang sedang ditunggu', 'Tugas berstatus Waiting for muncul di sini.'],
    all: ['Tidak ada tugas aktif', 'Semua tugas yang belum selesai muncul di sini.'],
    completed: ['Belum ada tugas yang selesai', 'Tugas yang selesai dalam 7 hari terakhir muncul di sini.'],
    project: ['Belum ada tugas aktif di sini', 'Tugas yang ditambahkan dari halaman ini langsung masuk ke sini.'],
    search: ['Tidak ada tugas yang cocok', 'Coba kata lain, atau tekan Esc untuk kembali.'],
  }
  const BATCH = 100

  let view = $state.raw<Page>({ kind: 'today' })
  let layout = $state<Layout>('list')
  /** What the core answered for this view. */
  let all = $state.raw<Task[]>([])
  let filter = $state.raw<Filter>(NO_FILTER)
  let sort = $state<Sort>('default')
  /** Names of the closed sections. */
  let folded = $state.raw<string[]>([])
  /** The month the calendar shows. */
  let month = $state('')
  /** Why the first load failed. Later failures leave the list as it was. */
  let broken = $state('')
  let side = $state.raw<Sidebar | null>(null)
  let status = $state.raw<Status>({ state: 'synced' })
  /** The user asked Notion for changes and it has not answered yet. */
  let syncing = $state(false)
  /** Null while the Todoist mirror is off. */
  let mirror = $state.raw<Status | null>(null)
  /** Null while tasks are not sent to Calendar. */
  let agenda = $state.raw<Status | null>(null)
  /** Null while the lectures are off. */
  let kuliah = $state.raw<Status | null>(null)
  /** Why they could not be switched on. */
  let kuliahError = $state('')
  /** The week of lectures that is open. */
  let lessons = $state.raw<LecturePage | null>(null)
  /** Colors of the courses, by ID. */
  let courseHues = $state.raw<Record<string, number>>({})
  let dialog = $state.raw<Dialog | null>(null)
  let toast = $state.raw<{ text: string; undo: boolean; error: boolean } | null>(null)
  let currentId = $state<string | null>(null)
  let query = $state('')
  let adding = $state(false)
  let limit = $state(BATCH)
  let atLogin = $state(false)
  /** Height of the bar the list scrolls under. */
  let top = $state(56)
  let list = $state<HTMLElement>()
  let composer = $state<Composer>()
  let lessonsPanel = $state<Lectures>()
  let panel: SidebarPanel
  let beforeSearch: Page = { kind: 'today' }
  let toastTimer: ReturnType<typeof setTimeout>
  /** The width of an iPhone, where the sidebar is a drawer over the list. The same is in app.css. */
  const phone = new MediaQuery('(max-width: 559px)')
  let drawer = $state(false)
  /** How much of the page the keyboard of an iPad or iPhone covers. */
  let covered = $state(0)

  const today = $derived(side?.today ?? '')
  const projects = $derived(new Map(side?.projects.map((p) => [p.id, p])))
  /** From these two, the calendar shows every task with a date: a month of only today would be empty. */
  const wide = $derived(layout === 'calendar' && (view.kind === 'today' || view.kind === 'upcoming'))
  /** Only Today has a board. Elsewhere that choice shows the list, and is still there on the way back. */
  const layouts = $derived(LAYOUTS.filter((l) => l.kind !== 'board' || view.kind === 'today'))
  const shape = $derived(layouts.some((l) => l.kind === layout) ? layout : 'list')
  /** The one `C` turns to. */
  const nextLayout = $derived(layouts[(layouts.findIndex((l) => l.kind === shape) + 1) % layouts.length]!)
  const isArea = $derived(view.kind === 'project' && !!projects.get(view.arg)?.area)
  const headingIcon = $derived.by((): IconName => {
    if (wide) return 'calendar'
    if (view.kind === 'areas') return 'area'
    if (view.kind === 'projects') return 'project'
    return isArea ? 'area' : view.kind
  })
  /** The projects or areas of an overview, null everywhere else. */
  const overview = $derived(isTasks(view) || view.kind === 'lectures' ? null : listed(side?.projects ?? [], view.kind === 'areas'))
  const heading = $derived.by(() => {
    if (wide) return 'Kalender'
    if (view.kind === 'project') return projects.get(view.arg)?.name ?? 'Proyek'
    if (view.kind === 'search') return 'Pencarian'
    if (view.kind === 'areas') return 'Area'
    if (view.kind === 'projects') return 'Proyek'
    if (view.kind === 'lectures') return 'Kuliah'
    return VIEWS.find((v) => v.kind === view.kind)?.name
  })

  const arranged = $derived(arrange(all, filter, sort, side?.priorities ?? [], today))
  const overdue = $derived(view.kind === 'today' ? arranged.filter((r) => r.date && deadline(r)! < today) : [])
  const sections = $derived.by(() => {
    if (view.kind === 'today' && overdue.length) {
      return [
        { name: 'Terlambat', rows: overdue },
        { name: 'Hari ini', rows: arranged.filter((r) => deadline(r)! >= today) },
      ].filter((s) => s.rows.length)
    }
    if (view.kind === 'upcoming') {
      const days = [...Map.groupBy(arranged, (r) => r.date!)].sort(([a], [b]) => a.localeCompare(b))
      return days.map(([date, rows]) => ({ name: longLabel(date), rows }))
    }
    return [{ name: '', rows: arranged }]
  })
  const board = $derived(shape === 'board' ? columns(arranged, side?.statuses ?? []) : [])
  /** The tasks the keyboard moves through: what is on screen, in that order. */
  const rows = $derived.by(() => {
    if (shape === 'board') return board.flatMap((c) => c.rows)
    if (shape === 'list') return sections.flatMap((s) => (folded.includes(s.name) ? [] : s.rows))
    const due = (task: Task) => `${task.date} ${task.time ?? ''}`
    return arranged.filter((r) => r.date).sort((a, b) => due(a).localeCompare(due(b)))
  })
  const index = $derived(rows.findIndex((r) => r.id === currentId))
  const current = $derived(rows[index])
  /** Keys act on the current row, so it is always on screen, also when another order puts it further down. */
  const drawn = $derived(Math.max(limit, index + 1))
  /** The first rows, still in their sections. */
  const shown = $derived.by(() => {
    let left = drawn
    return sections.map((section) => {
      const closed = folded.includes(section.name)
      const rows = closed ? [] : section.rows.slice(0, Math.max(left, 0))
      left -= rows.length
      return { ...section, closed, rows, count: section.rows.length }
    })
  })

  const summary = $derived.by(() => {
    if (overview) return `${overview.length} ${view.kind === 'areas' ? 'area' : 'proyek'} aktif`
    if (view.kind === 'lectures') {
      if (!lessons?.ready) return ''
      const late = lessons.overdue.length
      return `${lessons.courses.length} mata kuliah aktif${late ? ` • ${late} belum dicatat` : ''}`
    }
    const count = arranged.length
    if (count !== all.length) return `${count} dari ${all.length} tugas`
    if (layout === 'calendar') return `${rows.length} tugas bertanggal`
    switch (view.kind) {
      case 'today':
        return `${count} tugas • ${overdue.length ? `${overdue.length} terlambat` : 'Fokus pada hari ini'}`
      case 'upcoming':
        return `${count} tugas • 7 hari ke depan`
      case 'completed':
        return `${count} tugas • 7 hari terakhir`
      case 'search':
        return `${count} tugas cocok dengan “${view.arg}”`
      case 'project':
        return `${count} tugas aktif • ${isArea ? 'Area' : 'Proyek'}`
      case 'inbox':
        return `${count} tugas • Belum masuk proyek`
      default:
        return `${count} tugas aktif`
    }
  })

  // ---- data ------------------------------------------------------------------------

  let latest = 0
  /** Whether the next answer may scroll to the current row. Only what the user did here may. */
  let reveal = true
  /** What is being opened. `view` and `layout` follow together with their rows, never before them. */
  let target: { view: Page; layout: Layout } = { view: { kind: 'today' }, layout: 'list' }

  /** The store changed behind the page. The list stays where the user scrolled it. */
  const refresh = () => load(false)

  /** Asked for by hand: the button, Cmd+R, or pulling the list down. News shows itself, so only a failure is said. */
  async function syncNow() {
    syncing = true
    await sync().catch((error) => say(String(error), { error: true }))
    syncing = false
  }

  /** Reloads the list and sidebar. A slower, older answer never replaces a newer one. */
  async function load(byUser = true) {
    reveal ||= byUser
    const request = ++latest
    const next = target
    const dated = next.layout === 'calendar' && (next.view.kind === 'today' || next.view.kind === 'upcoming')
    try {
      const [newRows, newLessons, newSide] = await Promise.all([
        isTasks(next.view) ? call<Task[]>({ cmd: 'view', view: dated ? { kind: 'all' } : next.view }) : [],
        next.view.kind === 'lectures' ? call<LecturePage>({ cmd: 'lectures', week: next.view.week }) : null,
        call<Sidebar>({ cmd: 'sidebar' }),
      ])
      if (request !== latest) return
      const moved = next.view !== view || next.layout !== layout
      if (moved) {
        currentId = null
        limit = BATCH
        list?.scrollTo(0, 0)
      }
      if (next.view !== view) filter = NO_FILTER
      const position = Math.max(index, 0)
      view = next.view
      layout = next.layout
      all = newRows
      if (newLessons) {
        const { courses, overdue, days, open } = newLessons
        const shown = [...overdue, ...days.flatMap((d) => d.rows), ...open.overdue, ...open.ahead, ...open.undated]
        courseHues = tint('course-hues', [...courses.map((c) => c.id), ...shown.flatMap((r) => r.offering ?? [])])
      }
      lessons = newLessons
      side = { ...newSide, projects: colored(newSide.projects) }
      broken = ''
      if (moved && layout === 'calendar') turn(newSide.today.slice(0, 7))
      keepCurrent(position)
      await tick()
      const field = document.activeElement
      // A note that is being written keeps the focus.
      if (!dialog && !(field instanceof HTMLTextAreaElement) && (field === document.body || list?.contains(field))) {
        focusRow(reveal)
      }
      if (request === latest) reveal = false
    } catch (error) {
      // Otherwise every later refresh would ask for the page that cannot be opened.
      if (request === latest) target = { view, layout }
      if (side) say(String(error), { error: true })
      else broken = String(error)
    }
  }

  /** A color for every ID, the same as last time. */
  function tint(key: string, ids: string[]): Record<string, number> {
    const chosen = hues(ids, JSON.parse(localStorage.getItem(key) ?? '{}'))
    localStorage.setItem(key, JSON.stringify(chosen))
    return chosen
  }

  function colored(projects: Project[]): Project[] {
    const chosen = tint('hues', projects.filter((p) => p.area).map((p) => p.id))
    return projects.map((p) => (p.area ? { ...p, hue: chosen[p.id] } : p))
  }

  /** When the current task leaves the list, the one that takes its place becomes current. */
  function keepCurrent(position = Math.max(index, 0)) {
    if (layout === 'calendar' || rows.some((r) => r.id === currentId)) return
    currentId = rows[Math.min(position, rows.length - 1)]?.id ?? null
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

  function focusRow(scroll = true) {
    const row = list?.querySelector<HTMLElement>('li.current')
    row?.focus({ preventScroll: true })
    if (scroll) row?.scrollIntoView({ block: 'nearest' })
  }

  async function select(id: string | undefined) {
    if (!id) return
    currentId = id
    const at = rows.findIndex((r) => r.id === id)
    if (at >= limit - 10) limit = at + BATCH
    if (layout === 'calendar') month = rows[at]?.date?.slice(0, 7) ?? month
    await tick()
    focusRow()
  }

  function edit(task: Task) {
    currentId = task.id
    dialog = { kind: 'edit', task }
  }

  async function show(next: Page) {
    target = { ...target, view: next }
    adding = false
    if (next.kind !== 'search') {
      query = ''
      panel.blurSearch()
    }
    await load()
  }

  async function arrangeAs(next: Layout) {
    target = { ...target, layout: next }
    await load()
  }

  /** Shows a month. Keys must not act on a task that is out of sight, so the current one changes too. */
  function turn(to: string) {
    month = to
    const inMonth = rows.filter((r) => r.date!.startsWith(to))
    currentId = (inMonth.find((r) => r.date! >= today) ?? inMonth[0])?.id ?? null
  }

  function setFilter(next: Filter) {
    filter = next
    limit = BATCH
    if (layout === 'calendar') turn(month)
    else keepCurrent(0)
  }

  function setSort(next: Sort) {
    sort = next
    list?.scrollTo(0, 0)
  }

  function fold(name: string) {
    folded = folded.includes(name) ? folded.filter((n) => n !== name) : [...folded, name]
    keepCurrent(0)
  }

  async function showUndated() {
    target = { view: wide ? { kind: 'all' } : view, layout: 'list' }
    await load()
    setFilter({ ...NO_FILTER, due: 'none' })
  }

  function onsearch() {
    if (view.kind !== 'search') beforeSearch = view
    if (query.trim()) show({ kind: 'search', arg: query })
    else show(beforeSearch).then(() => panel.focusSearch())
  }

  function onsearchkey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      if (view.kind === 'search') show(beforeSearch)
      else panel.blurSearch(), focusRow()
    } else if (event.key === 'ArrowDown' || (event.key === 'Enter' && !event.isComposing)) {
      drawer = false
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
      const { next, unknown_rule, elsewhere } = await call<Completed>({ cmd: 'complete', id: task.id })
      const when = next && dueLabel(next, today)
      const after = when
        ? `. Berikutnya ${when}`
        : unknown_rule
          ? `. Pengulangan “${task.repeats}” tidak dikenali, jadi tugas berikutnya tidak dibuat`
          : elsewhere
            ? '. Berikutnya dibuat di Mac'
            : ''
      say(`Selesai: ${task.title}${after}`, { undo: true })
    } catch (error) {
      say(String(error), { error: true })
    }
    await load()
  }

  function put(task: Task, status: string) {
    if (status === DONE) complete(task)
    else run({ cmd: 'update', id: task.id, status }, `Status ${status}: ${task.title}`)
  }

  /** The arrow keys on the board: to the next column with tasks, or with the task to the next one that takes it. */
  function sideways(step: 1 | -1, carry: boolean) {
    const from = board.findIndex((c) => c.rows.some((r) => r.id === currentId))
    if (from < 0) return
    const beside = step > 0 ? board.slice(from + 1) : board.slice(0, from).reverse()
    if (carry) {
      const to = beside.find((c) => c.target)?.status
      if (to) put(current!, to)
      return
    }
    const at = board[from]!.rows.findIndex((r) => r.id === currentId)
    const rows = beside.find((c) => c.rows.length)?.rows
    if (rows) select(rows[Math.min(at, rows.length - 1)]!.id)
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
      lessonsPanel?.undone()
    } catch (error) {
      say(String(error), { error: true })
    }
    await load()
  }

  function open(task: Task) {
    if (task.url) openInNotion(task.url).catch((error) => say(String(error), { error: true }))
    else say('Tugas ini belum terkirim ke Notion')
  }

  function openLecture(url: string | null) {
    if (url) openInNotion(url).catch((error) => say(String(error), { error: true }))
  }

  async function assign(lecture: Lecture) {
    adding = true
    await tick()
    composer?.begin(lecture.task, lecture.id)
  }

  /** A reminder was clicked. */
  async function showLecture(id: string) {
    // An edit form may hold unsaved changes.
    if (dialog?.kind === 'edit' || dialog?.kind === 'lecture') return
    dialog = null
    await show({ kind: 'lectures', week: 0 })
    lessonsPanel?.pick(id)
  }

  function startAdding() {
    if (adding) composer?.focus()
    adding = true
  }

  function stopAdding() {
    adding = false
    tick().then(() => focusRow())
  }

  function added({ title, place, warning }: Added, assigned: boolean) {
    if (warning) say(`Tugas tersimpan di ${place}, tetapi Ada Tugas tidak tercentang: ${warning}`, { error: true })
    else say(`Ditambahkan ke ${place}: ${title}`, { undo: true })
    // One lecture, one task: back to the page it came from.
    if (assigned) stopAdding()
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
          ? 'Tugas Hari ini dikirim ke Todoist. Centang di sana menyelesaikan tugas di sini'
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
          ? 'Tugas bertanggal akan ditulis ke Calendar'
          : 'Penulisan ke Calendar dimatikan. Acara yang sudah ada di sana dibiarkan',
      )
    } catch (error) {
      say(String(error), { error: true })
    }
  }

  async function toggleLectures() {
    try {
      kuliah = await lectures(!kuliah)
      kuliahError = ''
      say(
        kuliah
          ? 'Halaman Kuliah aktif. Buka dengan ⌘9'
          : 'Halaman Kuliah dimatikan. Catatan yang belum terkirim tetap tersimpan di Mac ini',
      )
      if (!kuliah) leaveLectures()
    } catch (error) {
      kuliahError = String(error)
      say(kuliahError, { error: true })
    }
  }

  function leaveLectures() {
    if (view.kind === 'lectures' || target.view.kind === 'lectures') show({ kind: 'today' })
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
    if (dialog?.kind !== 'edit' && dialog?.kind !== 'lecture') dialog = { kind }
  }

  function dateOptions(tasks: Task[]): Option[] {
    const to = (date: string | null, time: string | null = null) => () => {
      const what = tasks.length === 1 ? tasks[0]!.title : `${tasks.length} tugas`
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
    const what = tasks.length === 1 ? tasks[0]!.title : `${tasks.length} tugas`
    // Whole days have no time, so a time ends the range and its deadline goes with it.
    const range = time ? tasks.find((t) => t.until && !t.time && t.until > date) : undefined
    const lost = range ? `. Rentang sampai ${shortLabel(range.until!)} dihapus` : ''
    return {
      label: `${longLabel(date)} ${date.slice(0, 4)}${time ? ` ${time}` : ''}`,
      run: () => run({ cmd: 'reschedule', ids: tasks.map((t) => t.id), date, time }, `Dijadwalkan ${when}: ${what}${lost}`),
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
          { label: task.complete ? 'Buka lagi tugas ini' : 'Selesaikan tugas ini', hint: 'X', run: () => toggle(task) },
          { label: 'Edit tugas ini', hint: 'E', run: () => (dialog = { kind: 'edit', task }) },
          { label: 'Jadwalkan ulang tugas ini', hint: 'T', run: () => (dialog = { kind: 'date', tasks: [task] }) },
          { label: 'Pindahkan tugas ini', hint: 'M', run: () => (dialog = { kind: 'project', task }) },
          { label: 'Buka tugas ini di Notion', hint: '⌘O', run: () => open(task) },
        ]
      : []
    const lecture = view.kind === 'lectures' ? lessonsPanel?.selected() : undefined
    const onLecture: Option[] = lecture
      ? [
          {
            label: lecture.status === HELD ? 'Kembalikan pertemuan ini ke Terjadwal' : 'Tandai pertemuan ini Terlaksana',
            hint: 'X',
            run: () => lessonsPanel?.mark(lecture),
          },
          { label: 'Edit pertemuan ini', hint: 'E', run: () => (dialog = { kind: 'lecture', lecture }) },
          { label: 'Buat tugas dari pertemuan ini', hint: 'G', run: () => void assign(lecture) },
          { label: 'Buka pertemuan ini di Notion', hint: '⌘O', run: () => openLecture(lecture.url) },
        ]
      : []
    return [
      { label: 'Tambah tugas', hint: 'A', run: startAdding },
      ...VIEWS.map((v) => ({ label: `Buka ${v.name}`, run: () => void show({ kind: v.kind }) })),
      { label: 'Buka semua area', hint: '⌘7', run: () => void show({ kind: 'areas' }) },
      { label: 'Buka semua proyek', hint: '⌘8', run: () => void show({ kind: 'projects' }) },
      ...(kuliah
        ? [
            { label: 'Buka Kuliah', hint: '⌘9', run: () => void show({ kind: 'lectures', week: 0 }) },
            { label: 'Buka pertemuan yang belum terlaksana', run: () => void show({ kind: 'lectures', week: 0, tab: 'open' }) },
          ]
        : []),
      ...onTask,
      ...onLecture,
      ...(overdue.length
        ? [{ label: 'Jadwalkan ulang semua yang terlambat', hint: '⇧T', run: () => (dialog = { kind: 'date', tasks: overdue }) }]
        : []),
      { label: 'Urungkan', hint: '⌘Z', run: undo },
      { label: 'Cari', hint: '/', run: () => panel.focusSearch() },
      ...layouts
        .filter((l) => l.kind !== shape)
        .map((l) => ({
          label: `Tampilkan sebagai ${l.name.toLowerCase()}`,
          hint: l === nextLayout ? 'C' : undefined,
          run: () => void arrangeAs(l.kind),
        })),
      { label: 'Sinkronkan sekarang', hint: '⌘R', run: () => void syncNow() },
      { label: 'Status sinkronisasi dan konflik', run: showDetails },
      { label: 'Pengaturan', hint: '⌘,', run: () => showDialog('settings') },
      { label: 'Buka Picu saat login', hint: atLogin ? 'aktif' : 'nonaktif', run: toggleLogin },
      ...(native
        ? [
            { label: 'Kirim Hari ini ke Todoist', hint: mirror ? 'aktif' : 'nonaktif', run: toggleTodoist },
            { label: 'Kirim tugas ke Calendar', hint: agenda ? 'aktif' : 'nonaktif', run: toggleCalendar },
            { label: 'Halaman Kuliah', hint: kuliah ? 'aktif' : 'nonaktif', run: toggleLectures },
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

  /** Escape, and Back on Android (`MainActivity`): closes what is on top. False if there is nothing to close. */
  function back(): boolean {
    const top = [...document.querySelectorAll('dialog')].filter((d) => d.open).at(-1)
    if (top) top.close()
    else if (drawer) drawer = false
    else if (adding) stopAdding()
    else if (view.kind === 'search') show(beforeSearch)
    else return false
    return true
  }
  Object.assign(window, { picuBack: back })

  function onkeydown(event: KeyboardEvent) {
    if (dialog) return
    const typing = 
      event.target instanceof HTMLInputElement ||
      event.target instanceof HTMLTextAreaElement ||
      event.target instanceof HTMLSelectElement
    if (event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
      if (event.key === 'k') dialog = { kind: 'palette' }
      else if (event.key === 'n') startAdding()
      else if (event.key === 'f') panel.focusSearch(true)
      else if (event.key === 'r') syncNow()
      else if (VIEWS[Number(event.key) - 1]) show({ kind: VIEWS[Number(event.key) - 1]!.kind })
      else if (event.key === '7') show({ kind: 'areas' })
      else if (event.key === '8') show({ kind: 'projects' })
      else if (event.key === '9' && kuliah) show({ kind: 'lectures', week: 0 })
      else if (event.key === 'z' && !native) undoFocused() // the app menu handles it natively
      else if (event.key === 'o' && view.kind === 'lectures') openLecture(lessonsPanel?.selected()?.url ?? null)
      else if (event.key === 'o' && current) open(current)
      else return
      event.preventDefault()
      return
    }
    if (typing || event.metaKey || event.ctrlKey || event.altKey) return

    if (view.kind === 'lectures') {
      if (lessonsPanel?.key(event)) return event.preventDefault()
      // The other keys act on tasks, and there are none here.
      if (!['/', 'a', 'Escape'].includes(event.key)) return
    }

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
      case 'ArrowLeft':
      case 'ArrowRight':
        if (shape !== 'board') return
        sideways(event.key === 'ArrowRight' ? 1 : -1, event.shiftKey)
        break
      case '/':
        panel.focusSearch(true)
        break
      case 'a':
        startAdding()
        break
      case 'c':
        if (isTasks(view)) arrangeAs(nextLayout.kind)
        break
      case 'T':
        if (overdue.length) dialog = { kind: 'date', tasks: overdue }
        break
      case 'Escape':
        if (!back()) return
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

  /** The webview would leave Picu to open a file that is dropped on it. */
  function refuseFiles(event: DragEvent) {
    if (!event.dataTransfer?.types.includes('Files')) return
    event.preventDefault()
    event.dataTransfer.dropEffect = 'none'
  }

  /** Renders the next batch when the end of a long list comes into view. */
  function more(sentinel: HTMLElement) {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) limit += BATCH
    })
    observer.observe(sentinel)
    return () => observer.disconnect()
  }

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

  $effect(() => {
    const seen = window.visualViewport!
    const measure = () =>
      (covered = Math.max(0, document.documentElement.clientHeight - seen.height - seen.offsetTop))
    seen.addEventListener('resize', measure)
    seen.addEventListener('scroll', measure)
    return () => {
      seen.removeEventListener('resize', measure)
      seen.removeEventListener('scroll', measure)
    }
  })

  follow(
    (next) => (status = next),
    (next) => (mirror = next),
    (next) => (agenda = next),
    (next) => {
      kuliah = next
      if (!next) leaveLectures()
    },
    showLecture,
    refresh,
    undoFocused,
    showDialog,
  )
  load()
  loginItem().then((on) => (atLogin = on))
  // Says so when another app already holds the Quick Add shortcut.
  shortcut().catch((error) => say(String(error), { error: true }))
</script>

<svelte:window {onkeydown} onfocus={refresh} ondragover={refuseFiles} ondrop={refuseFiles} />

{#snippet row(task: Task, card = false)}
  <Row
    {task}
    {card}
    {today}
    {projects}
    priorities={side?.priorities ?? []}
    current={task.id === currentId}
    within={view.kind === 'project' ? view.arg : null}
    ontoggle={() => toggle(task)}
    onselect={() => (phone.current ? edit(task) : select(task.id))}
    onedit={() => edit(task)}
    ondate={() => (dialog = { kind: 'date', tasks: [task] })}
    onmove={() => (dialog = { kind: 'project', task })}
    onopen={() => open(task)}
  />
{/snippet}

<div class={['app', { drawer }]}>
  <SidebarPanel
    bind:this={panel}
    bind:query
    {side}
    {view}
    lists={VIEWS}
    {status}
    {mirror}
    {agenda}
    {kuliah}
    onshow={(to) => ((drawer = false), show(to))}
    {onsearch}
    {onsearchkey}
    onstatus={() => ((drawer = false), showDetails())}
    ondialog={(kind) => ((drawer = false), showDialog(kind))}
  />
  {#if drawer}<button class="scrim" aria-label="Tutup menu" onclick={() => (drawer = false)}></button>{/if}

  <main inert={drawer && phone.current}>
    <div class="top" bind:offsetHeight={top}>
      <header data-tauri-drag-region>
        <button class="icon-button menu" aria-label="Buka menu" aria-expanded={drawer} onclick={() => (drawer = true)}>
          <Icon name="menu" size={20} />
        </button>
        <span class="icon"><Icon name={headingIcon} size={18} /></span>
        <h1 title={heading}>{heading}</h1>
        {#if side}<p>{summary}</p>{/if}
        <button
          class={['icon-button', 'sync', { syncing }]}
          aria-label="Sinkronkan sekarang"
          aria-busy={syncing}
          title="Sinkronkan sekarang (⌘R)"
          onclick={syncNow}
        >
          <Icon name="refresh" />
        </button>
        <button class="button" aria-label="Tambah tugas" onclick={startAdding}>
          <Icon name="add" /><span>Tambah tugas</span><kbd>A</kbd>
        </button>
      </header>
      <div class={['tools', { overview: !isTasks(view) }]}>
        {#if isTasks(view)}<Toolbar
          tasks={all}
          {filter}
          {sort}
          layout={shape}
          {layouts}
          order={view.kind === 'completed' ? 'Terakhir selesai' : 'Deadline'}
          {projects}
          priorities={side?.priorities ?? []}
          onfilter={setFilter}
          onsort={setSort}
          onlayout={arrangeAs}
        />{/if}
      </div>
      {#if adding}
        <div class="add">
          <Composer
            bind:this={composer}
            view={isTasks(view) ? view : { kind: 'inbox' }}
            {today}
            onadded={added}
            onclose={stopAdding}
            onerror={(message) => say(message, { error: true })}
          />
        </div>
      {/if}
    </div>
    <Pull {list} {top} onpull={syncNow} />
    <div class="list" bind:this={list} style:padding-top="{top + 6}px" style:scroll-padding-top="{top + 6}px">
      {#if broken}
        <div class="empty">
          <h2>Daftar tugas tidak bisa dibuka</h2>
          <p>{broken}</p>
          <button class="button" onclick={() => load()}>Coba lagi</button>
        </div>
      {:else if !side}
        <div class="empty"><p>Memuat tugas…</p></div>
      {:else if view.kind === 'areas'}
        <Areas areas={overview ?? []} onopen={(id) => show({ kind: 'project', arg: id })} />
      {:else if view.kind === 'projects'}
        <Projects projects={overview ?? []} {today} onopen={(id) => show({ kind: 'project', arg: id })} />
      {:else if view.kind === 'lectures'}
        {#if lessons}
          {#key `${view.week} ${view.tab}`}
            <Lectures
              bind:this={lessonsPanel}
              page={lessons}
              hues={courseHues}
              week={view.week}
              tab={view.tab ?? 'week'}
              status={kuliah}
              ontab={(tab) => show({ kind: 'lectures', week: 0, tab })}
              onweek={(week) => show({ kind: 'lectures', week })}
              onrun={run}
              onedit={(lecture) => (dialog = { kind: 'lecture', lecture })}
              onassign={assign}
              onopen={openLecture}
            />
          {/key}
        {/if}
      {:else if layout === 'calendar'}
        <Month
          tasks={rows}
          {month}
          {today}
          {currentId}
          priorities={side.priorities}
          undated={arranged.length - rows.length}
          onmonth={turn}
          onselect={(task) => (phone.current ? edit(task) : select(task.id))}
          onedit={edit}
          onundated={showUndated}
        />
      {:else if shape === 'board' && arranged.length}
        <Board columns={board} onselect={(task) => (currentId = task.id)} onput={put}>
          {#snippet card(task)}{@render row(task, true)}{/snippet}
        </Board>
      {:else}
        {#each shown as section (section.name)}
          {#if section.name}
            <div class="section">
              <h2>
                <button class={{ closed: section.closed }} aria-expanded={!section.closed} onclick={() => fold(section.name)}>
                  {section.name}<span class="count">{section.count}</span><Icon name="down" size={14} />
                </button>
              </h2>
              {#if section.name === 'Terlambat'}
                <button class="quiet" onclick={() => (dialog = { kind: 'date', tasks: overdue })}>
                  Jadwalkan ulang semua <kbd>⇧T</kbd>
                </button>
              {/if}
            </div>
          {/if}
          <ul aria-label={section.name || heading}>
            {#each section.rows as task (task.id)}{@render row(task)}{/each}
          </ul>
        {/each}
        {#if rows.length > drawn}
          {#key limit}<div {@attach more}></div>{/key}
        {:else if !all.length}
          <div class="empty">
            <Icon name={headingIcon} size={32} />
            <h2>{EMPTY[view.kind][0]}</h2>
            <p>{EMPTY[view.kind][1]}</p>
            {#if view.kind !== 'search' && view.kind !== 'completed'}
              <button class="button" onclick={startAdding}>Tambah tugas</button>
            {/if}
          </div>
        {:else if !arranged.length}
          <div class="empty">
            <h2>Tidak ada tugas yang cocok</h2>
            <p>{all.length} tugas di daftar ini tersembunyi oleh filter.</p>
            <button class="button" onclick={() => setFilter(NO_FILTER)}>Hapus filter</button>
          </div>
        {/if}
      {/if}
    </div>
  </main>
</div>

<div class="toast" role="status" style:bottom="calc(16px + max({covered}px, env(safe-area-inset-bottom)))">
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
    title={dialog.tasks.length > 1 ? `Jadwalkan ulang ${dialog.tasks.length} tugas` : 'Jadwalkan ulang'}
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
    onchange={refresh}
    onopen={() => dialog?.kind === 'edit' && open(dialog.task)}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'lecture'}
  <LectureEditor
    lecture={dialog.lecture}
    statuses={lessons?.statuses ?? []}
    modes={lessons?.modes ?? []}
    onsave={(command) => run(command, 'Pertemuan disimpan')}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'details'}
  <Details
    details={dialog.details}
    {status}
    {mirror}
    {agenda}
    {kuliah}
    {today}
    projects={side?.projects ?? []}
    onretry={() => run({ cmd: 'retry' }).then(closeDialog)}
    ondrop={(id) => run({ cmd: 'drop_failed', id }).then(showDetails)}
    ondroplecture={(id) => run({ cmd: 'drop_lecture', id }).then(showDetails)}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'settings'}
  <Settings
    {atLogin}
    {mirror}
    {agenda}
    {kuliah}
    {kuliahError}
    onlogin={toggleLogin}
    ontodoist={toggleTodoist}
    oncalendar={toggleCalendar}
    onkuliah={toggleLectures}
    onclose={closeDialog}
  />
{:else if dialog?.kind === 'shortcut'}
  <Shortcut onsaved={(keys) => say(`Pintasan Quick Add: ${keys}`)} onclose={closeDialog} />
{:else if dialog?.kind === 'tutorial'}
  <Tutorial kuliah={kuliah !== null} onclose={closeDialog} />
{:else if dialog?.kind === 'keys'}
  <Keys kuliah={kuliah !== null} onclose={closeDialog} />
{/if}

<style>
  .app {
    background: var(--side);
    display: grid;
    grid-template-columns: var(--sidebar) 1fr;
    height: 100%;
    padding: env(safe-area-inset-top) env(safe-area-inset-right) 0 env(safe-area-inset-left);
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

  /* The list is a sheet of paper on the desk that the sidebar is part of. */
  main {
    /* Wide windows get wider margins, not longer lines. */
    --edge: max(26px, (100cqw - 1080px) / 2);
    margin: 8px 8px max(8px, env(safe-area-inset-bottom)) 0;
    overflow: hidden;
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 14px;
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 52px;
    padding: 0 var(--edge);
    border-bottom: 1px solid var(--line);
  }

  .icon {
    color: var(--muted-tint);
    pointer-events: none;
  }

  h1 {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: 17px;
    font-weight: 600;
    line-height: 24px;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  header p {
    flex: 1 1000 0;
    min-width: 0;
    margin: 2px 0 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 13px;
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }

  header .button {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    height: 32px;
    margin-left: auto;
    padding: 0 10px 0 8px;
  }

  /* Fingers pull the list down instead. */
  .sync {
    display: none;
  }

  @media (hover: hover) {
    .sync {
      display: grid;
      margin-left: auto;
    }

    header .sync + .button {
      margin-left: 0;
    }
  }

  .syncing :global(svg) {
    animation: turn 800ms linear infinite;
  }

  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }

  header kbd {
    margin-left: 4px;
    font-size: 12px;
  }

  .tools {
    padding: 10px var(--edge) 8px;
  }

  .overview {
    padding: 4px;
  }

  /* The new task lies on the list like a card. */
  .add {
    margin: 0 calc(var(--edge) - 10px) 12px;
    padding: 4px 4px 12px;
    background: var(--sheet);
    border-radius: 12px;
    box-shadow: var(--card);
  }

  .list {
    height: 100%;
    padding: 0 calc(var(--edge) - 10px) 64px;
    overflow-y: auto;
  }

  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 2px;
    padding: 4px 10px;
    background: var(--side);
    border-radius: 8px;
  }

  ul + .section {
    margin-top: 18px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    line-height: 24px;
  }

  h2 button {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-left: -6px;
    padding: 0 6px;
    border-radius: 7px;
  }

  h2 button:hover,
  .quiet:hover {
    background: var(--press);
  }

  h2 :global(svg) {
    color: var(--muted);
    transition: transform 150ms var(--ease);
  }

  .closed > :global(svg) {
    transform: rotate(-90deg);
  }

  .count {
    color: var(--muted);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  .quiet {
    margin-right: -4px;
    padding: 2px 8px;
    color: var(--muted-tint);
    font-size: 13px;
    border-radius: 7px;
  }

  .empty {
    display: grid;
    justify-items: center;
    margin: 14vh 24px 0;
    color: var(--muted);
    text-align: center;
  }

  .empty h2 {
    margin-top: 12px;
    color: var(--text);
  }

  .empty p {
    max-width: 44ch;
    margin: 2px 0 0;
  }

  .empty .button {
    margin-top: 16px;
    color: var(--text);
  }

  .toast {
    position: fixed;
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

  .menu,
  .scrim {
    display: none;
  }

  @media (max-width: 559px) {
    .app {
      grid-template-columns: 1fr;
      background: var(--bg);
    }

    .app > :global(aside) {
      display: none;
    }

    .drawer > :global(aside) {
      position: fixed;
      z-index: 3;
      inset: 0 auto 0 0;
      display: flex;
      width: min(320px, 84vw);
      padding-top: env(safe-area-inset-top);
      background: var(--side);
      box-shadow: var(--shadow);
    }

    .scrim {
      position: fixed;
      z-index: 2;
      inset: 0;
      display: block;
      background: light-dark(rgb(0 0 0 / 0.16), rgb(0 0 0 / 0.4));
    }

    main {
      margin: 0;
      border-width: 0;
      border-radius: 0;
    }

    .list {
      padding-bottom: calc(64px + env(safe-area-inset-bottom));
    }

    .menu {
      display: grid;
      width: 36px;
      height: 36px;
      margin-left: -8px;
    }

    header .button {
      height: 36px;
    }

    .toast > div {
      max-width: calc(100% - 24px);
    }
  }

  @container (max-width: 520px) {
    .top,
    .list {
      --edge: 16px;
    }

    .list {
      padding-inline: 6px;
    }

    header p,
    header kbd,
    header .button span,
    .quiet kbd {
      display: none;
    }

    header .button {
      padding: 0 8px;
    }
  }
</style>
