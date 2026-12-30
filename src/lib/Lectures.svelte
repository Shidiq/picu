<script lang="ts">
  // One week of lectures, those still to be held, and the courses of this semester. The core decides what belongs where.
  import { onDestroy, tick } from 'svelte'
  import { HELD, lectureHours, lectureName, type Command, type Lecture, type LecturePage, type LectureTab, type Status } from './backend.ts'
  import { addDays, label, longLabel } from './dates.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    page,
    hues,
    week,
    tab,
    status,
    ontab,
    onweek,
    onrun,
    onedit,
    onassign,
    onopen,
  }: {
    page: LecturePage
    /** Colors of the courses, by ID. */
    hues: Record<string, number>
    /** Weeks from the current one. */
    week: number
    tab: LectureTab
    status: Status | null
    ontab: (tab: LectureTab) => void
    onweek: (week: number) => void
    onrun: (command: Command, text: string) => void
    onedit: (lecture: Lecture) => void
    /** Starts a task that comes from this lecture. */
    onassign: (lecture: Lecture) => void
    onopen: (url: string | null) => void
  } = $props()

  /** Null until something was selected; then the page says where to begin. */
  let currentId = $state<string | null>(null)
  /** Where the current lecture was, for when it leaves the page. */
  let position = 0
  /** The lecture whose note is being written, and the page as it was then: nothing moves until that is done. */
  let writing = $state.raw<{ lecture: Lecture; page: LecturePage } | null>(null)
  let text = $state('')
  let root: HTMLElement

  const TABS: { kind: LectureTab; name: string }[] = [
    { kind: 'week', name: 'Pekan ini' },
    { kind: 'open', name: 'Belum terlaksana' },
    { kind: 'courses', name: 'Mata kuliah' },
  ]

  const stillOpen = ({ open }: LecturePage) => [...open.overdue, ...open.ahead, ...open.undated]
  /** The lectures on screen, in that order. */
  const everything = (page: LecturePage) =>
    tab === 'week' ? [...page.overdue, ...page.days.flatMap((d) => d.rows)] : tab === 'open' ? stillOpen(page) : []
  const shown = $derived.by(() => {
    if (!writing) return page
    const { lecture, page: before } = writing
    const now = new Map([[lecture.id, lecture], ...everything(page).map((r) => [r.id, r] as const)])
    const fresh = (rows: Lecture[]) => rows.map((r) => now.get(r.id) ?? r)
    const { overdue, ahead, undated } = before.open
    return {
      ...page,
      overdue: fresh(before.overdue),
      days: before.days.map((d) => ({ ...d, rows: fresh(d.rows) })),
      open: { overdue: fresh(overdue), ahead: fresh(ahead), undated: fresh(undated) },
    }
  })
  const rows = $derived(everything(shown))
  const counts = $derived<Record<LectureTab, number>>({ week: 0, open: stillOpen(page).length, courses: page.courses.length })
  const current = $derived(
    rows.find((r) => r.id === currentId) ??
      (currentId === null ? rows.find((r) => r.id === page.selected) : undefined) ??
      rows[currentId === null ? 0 : Math.min(position, rows.length - 1)],
  )
  const sunday = $derived(addDays(page.monday, 6))

  $effect(() => {
    if (!current) return
    position = rows.indexOf(current)
    currentId = current.id
  })

  // Leaving the page must not cost anyone the note.
  onDestroy(() => close(true))

  async function focus() {
    await tick()
    root.querySelector<HTMLElement>('li.current')?.focus({ preventScroll: true })
    root.querySelector('li.current')?.scrollIntoView({ block: 'nearest' })
  }

  export function pick(id: string) {
    if (writing && writing.lecture.id !== id) close(true)
    if (!rows.some((r) => r.id === id)) return
    currentId = id
    focus()
  }

  function mark(lecture: Lecture) {
    const held = lecture.status === HELD
    if (writing) close(true)
    currentId = lecture.id
    if (!held) {
      // Opened before the answer: whoever types right after X must not lose a letter.
      text = lecture.note
      writing = { lecture: { ...lecture, status: HELD }, page }
    }
    onrun({ cmd: 'mark_lecture', id: lecture.id }, `${held ? 'Kembali terjadwal' : HELD}: ${lectureName(lecture)}`)
  }

  function close(save: boolean) {
    if (!writing) return
    const { lecture } = writing
    const note = text.trimEnd()
    writing = null
    if (save && note !== lecture.note.trimEnd()) {
      onrun({ cmd: 'edit_lecture', id: lecture.id, note }, `Catatan disimpan: ${lectureName(lecture)}`)
    }
  }

  /** The step that opened the note was undone. */
  export function undone() {
    if (writing && text === writing.lecture.note) close(false)
  }

  function onnotekey(event: KeyboardEvent) {
    if (event.isComposing) return
    if (event.key === 'Enter' && !event.shiftKey) close(true)
    else if (event.key === 'Escape') close(false)
    else return
    event.preventDefault()
    event.stopPropagation()
    focus()
  }

  /** What `App` offers in its list of commands. */
  export const selected = () => current
  export { mark }

  /** Whether the key meant something here. */
  export function key(event: KeyboardEvent): boolean {
    const at = rows.indexOf(current!)
    switch (event.key) {
      case 'ArrowDown':
      case 'j':
        if (current) pick(rows[Math.min(at + 1, rows.length - 1)]!.id)
        return true
      case 'ArrowUp':
      case 'k':
        if (current) pick(rows[Math.max(at - 1, 0)]!.id)
        return true
      case 'ArrowLeft':
      case 'ArrowRight':
        if (tab === 'week') onweek(week + (event.key === 'ArrowRight' ? 1 : -1))
        return true
      case 'c':
        ontab(TABS[(TABS.findIndex((t) => t.kind === tab) + 1) % TABS.length]!.kind)
        return true
      case 'x':
        if (current) mark(current)
        return true
      case 'Enter':
        // On a button it presses that button.
        if (event.target instanceof HTMLButtonElement) return false
        if (current) onedit(current)
        return true
      case 'e':
        if (current) onedit(current)
        return true
      case 'g':
        if (current) onassign(current)
        return true
    }
    return false
  }

  const dates = (r: Lecture) =>
    r.until ? `${longLabel(r.date!)} sampai ${longLabel(r.until)}` : label(r.date!, page.today)
</script>

{#snippet action(icon: IconName, name: string, key: string, run: () => void)}
  <button
    class="icon-button"
    aria-label={name}
    title="{name}  {key}"
    tabindex="-1"
    onclick={(event) => (event.stopPropagation(), run())}
    ondblclick={(event) => event.stopPropagation()}
  >
    <Icon name={icon} />
  </button>
{/snippet}

{#snippet lecture(r: Lecture, { dated = false, late = false } = {})}
  <!-- As in Row: the window handles the keys. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <li
    data-id={r.id}
    class={{ current: r.id === current?.id, held: r.status === HELD }}
    tabindex={r.id === current?.id ? 0 : -1}
    aria-current={r.id === current?.id}
    onclick={() => r.id !== writing?.lecture.id && pick(r.id)}
    ondblclick={() => r.id !== writing?.lecture.id && onedit(r)}
  >
    <button
      class="check"
      role="checkbox"
      aria-checked={r.status === HELD}
      aria-label="{lectureName(r)}, {HELD}"
      tabindex="-1"
      onclick={(event) => (event.stopPropagation(), mark(r))}
      ondblclick={(event) => event.stopPropagation()}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 7.6l3.4 3.6L17.6-.8" /></svg>
    </button>
    <div class="text">
      <div class="title">
        <span>{r.title || r.course}</span>
        {#if r.number !== null}<span class="number">Pertemuan {r.number}</span>{/if}
        {#if r.status !== HELD && r.status !== 'Terjadwal'}<span class="chip">{r.status}</span>{/if}
      </div>
      <div class="details">
        {#if r.date && (dated || r.until)}<span class={{ late }}>{dates(r)}</span>{/if}
        {#if r.time}<span class="time">{lectureHours(r)}</span>{/if}
        {#if r.title}<span class="chip hue{hues[r.offering ?? ''] ?? ''}">{r.course}</span>{/if}
        {#if r.topic}<span>{r.topic}</span>{/if}
        {#if r.room}<span>{r.room}</span>{/if}
        {#if r.mode}<span>{r.mode}</span>{/if}
        {#if r.assignment}<span>Ada tugas</span>{/if}
      </div>
      {#if r.id === writing?.lecture.id}
        <textarea
          rows="2"
          aria-label="Catatan {lectureName(r)}"
          aria-describedby="note-help"
          placeholder="Apa yang terjadi di kelas?"
          bind:value={text}
          onkeydown={onnotekey}
          {@attach (field) => {
            field.focus()
            field.setSelectionRange(field.value.length, field.value.length)
          }}
        ></textarea>
        <p id="note-help">Enter menyimpan, Esc menutup tanpa menyimpan, ⇧Enter baris baru</p>
      {:else if r.note}
        <p class="note">{r.note}</p>
      {/if}
    </div>
    {#if r.id !== writing?.lecture.id}
      <span class="actions">
        {@render action('add', 'Buat tugas', 'G', () => onassign(r))}
        {@render action('edit', 'Edit', 'E', () => onedit(r))}
        {@render action('external', 'Buka di Notion', '⌘O', () => onopen(r.url))}
      </span>
    {/if}
  </li>
{/snippet}

<div bind:this={root}>
  {#if !page.ready}
    <div class="empty">
      <h2>Data kuliah belum pernah ditarik</h2>
      <p>
        {#if status?.state === 'failed'}{status.reason}{:else if status?.state === 'offline'}Tidak ada koneksi ke Notion.
          Pertemuan muncul di sini setelah koneksi kembali.{:else}Sedang mengambil pertemuan dari Notion…{/if}
      </p>
    </div>
  {:else}
    <div class="tabs" role="group" aria-label="Bagian halaman Kuliah">
      {#each TABS as { kind, name } (kind)}
        <button title="{name}  C" aria-pressed={tab === kind} onclick={() => ontab(kind)}>
          {name}{#if counts[kind]}<span>{counts[kind]}</span>{/if}
        </button>
      {/each}
    </div>

    {#if tab === 'week'}
      {@render thisWeek()}
    {:else if tab === 'open'}
      {@render toBeHeld()}
    {:else}
      {@render courses()}
    {/if}
  {/if}
</div>

{#snippet thisWeek()}
  {@render part('Belum dicatat', shown.overdue, true)}
  <div class="bar">
    <h2>{label(page.monday, '')} sampai {label(sunday, '')}</h2>
    {#if week !== 0}<button class="quiet" onclick={() => onweek(0)}>Pekan ini</button>{/if}
    <button class="icon-button" aria-label="Pekan sebelumnya" title="Pekan sebelumnya  ←" onclick={() => onweek(week - 1)}>
      <Icon name="previous" />
    </button>
    <button class="icon-button" aria-label="Pekan berikutnya" title="Pekan berikutnya  →" onclick={() => onweek(week + 1)}>
      <Icon name="next" />
    </button>
  </div>
  {#each shown.days as day (day.date)}
    <h3 class="section">{day.date === page.today ? 'Hari ini' : longLabel(day.date)}<span>{day.rows.length}</span></h3>
    <ul aria-label={longLabel(day.date)}>
      {#each day.rows as r (r.id)}{@render lecture(r)}{/each}
    </ul>
  {:else}
    <p class="none">
      {#if week !== 0}Tidak ada kuliah di pekan itu.{:else if shown.overdue.length}Tidak ada kuliah lain pekan ini.{:else}Tidak
        ada kuliah pekan ini.{/if}
    </p>
  {/each}
{/snippet}

{#snippet part(name: string, rows: Lecture[], late = false)}
  {#if rows.length}
    <h2 class={['section', { late }]}>{name}<span>{rows.length}</span></h2>
    <ul aria-label={name}>
      {#each rows as r (r.id)}{@render lecture(r, { dated: true, late })}{/each}
    </ul>
  {/if}
{/snippet}

{#snippet toBeHeld()}
  {@render part('Sudah lewat', shown.open.overdue, true)}
  {@render part('Akan datang', shown.open.ahead)}
  {@render part('Tanpa tanggal', shown.open.undated)}
  {#if !rows.length}<p class="none">Semua pertemuan sudah terlaksana.</p>{/if}
  <!-- Those that took place, or never will. -->
  {#if page.undated > page.open.undated.length}
    <button class="quiet undated" onclick={() => onopen(page.url)}>
      {page.undated - page.open.undated.length} pertemuan lain tanpa tanggal. Lihat di Notion<Icon name="external" size={14} />
    </button>
  {/if}
{/snippet}

{#snippet courses()}
  {#if page.courses.length}
    <!-- Like the areas. -->
    <ul class="cards" aria-label="Mata kuliah aktif">
      {#each page.courses as course (course.id)}
        <li class="card">
          <span class="tile hue{hues[course.id] ?? ''}"><Icon name="lectures" size={18} /></span>
          <strong>{course.name || 'Tanpa nama'}</strong>
          <span class="about">{[course.class && `Kelas ${course.class}`, course.students !== null && `${course.students} mahasiswa`].filter(Boolean).join(', ')}</span>
          <span class="about">{[course.schedule, course.room].filter(Boolean).join(', ')}</span>
          <span class="about">{course.held ? `${course.held} pertemuan terlaksana` : 'Belum ada pertemuan terlaksana'}</span>
          {#if course.classroom || course.drive}
            <span class="links">
              {#if course.classroom}<button class="quiet" onclick={() => onopen(course.classroom)}>Classroom<Icon name="external" size={14} /></button>{/if}
              {#if course.drive}<button class="quiet" onclick={() => onopen(course.drive)}>Drive<Icon name="external" size={14} /></button>{/if}
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none">Belum ada mata kuliah berstatus Aktif di Course Offerings.</p>
  {/if}
{/snippet}

<style>
  h2,
  h3 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    line-height: 24px;
  }

  .tabs {
    display: flex;
    gap: 2px;
    width: fit-content;
    max-width: 100%;
    margin-bottom: 14px;
    padding: 2px;
    background: var(--fill);
    border-radius: 8px;
  }

  .tabs button {
    height: 26px;
    padding: 0 12px;
    overflow: hidden;
    color: var(--muted-tint);
    font-size: 13px;
    text-overflow: ellipsis;
    white-space: nowrap;
    border-radius: 6px;
  }

  .tabs button:hover {
    color: var(--text);
  }

  /* As the layout switch in Toolbar. */
  .tabs button[aria-pressed='true'] {
    color: var(--text);
    background: light-dark(#ffffff, #48443e);
    box-shadow: 0 0 0 0.5px rgb(0 0 0 / 0.08), 0 1px 2px rgb(0 0 0 / 0.12);
  }

  .tabs span {
    margin-left: 6px;
    color: var(--muted-tint);
    font-variant-numeric: tabular-nums;
  }

  .section {
    display: flex;
    gap: 8px;
    margin-bottom: 2px;
    padding: 4px 10px;
    background: var(--side);
    border-radius: 8px;
  }

  .section span {
    color: var(--muted);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    margin: 0 10px 8px;
    white-space: nowrap;
  }

  ul + .bar {
    margin-top: 24px;
  }

  .bar h2 {
    flex: 1;
    overflow: hidden;
    font-size: 16px;
    text-overflow: ellipsis;
  }

  ul + h3 {
    margin-top: 14px;
  }

  ul + h2 {
    margin-top: 20px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    min-height: 38px;
    padding: 8px 10px;
    border: 1px solid transparent;
    border-radius: 9px;
  }

  li:hover:not(.card) {
    --muted: var(--muted-tint);
    background: var(--hover);
  }

  .current,
  .current:hover:not(.card) {
    --muted: var(--muted-tint);
    background: var(--press);
  }

  /* As in Row: the tint and its edge are the focus mark. */
  .current:focus,
  .current:focus-within {
    background: var(--select);
    border-color: var(--select-line);
    outline: none;
  }

  /* As in Areas. */
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 12px;
    margin: 0 10px;
  }

  .card {
    flex-direction: column;
    gap: 0;
    padding: 14px;
    border-color: var(--edge-line);
    border-radius: 12px;
  }

  .tile {
    width: 34px;
    height: 34px;
    margin-bottom: 12px;
    border-radius: 9px;
  }

  strong {
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .about {
    margin-top: 2px;
    color: var(--muted-tint);
    font-size: 13px;
  }

  .about:empty {
    display: none;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    margin: auto -10px -6px;
    padding-top: 10px;
  }

  .check {
    position: relative;
    flex: none;
    width: 18px;
    height: 18px;
    margin-top: 1px;
    color: light-dark(#8f8c80, #8b887e);
    border: 1.5px solid currentColor;
    border-radius: 5px;
    transition: transform 120ms var(--ease);
  }

  .check::before {
    content: '';
    position: absolute;
    inset: -10px;
  }

  .check:active {
    transform: scale(0.9);
    transition-duration: 0s;
  }

  .check svg {
    display: block;
    overflow: visible;
  }

  .check path {
    fill: none;
    stroke: currentColor;
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0;
  }

  .check:hover path {
    opacity: 0.5;
  }

  .held .check {
    color: var(--done);
  }

  .held .check path {
    opacity: 1;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title,
  .details {
    display: flex;
    flex-wrap: wrap;
    gap: 0 8px;
    overflow-wrap: anywhere;
  }

  .title > span,
  .details > span {
    min-width: 0;
  }

  .number,
  .details {
    color: var(--muted);
  }

  .details {
    margin-top: 2px;
    font-size: 12px;
    line-height: 16px;
  }

  .time {
    font-variant-numeric: tabular-nums;
  }

  .late {
    color: var(--danger);
  }

  .chip {
    padding: 0 6px;
    color: var(--hue, var(--muted-tint));
    font-size: 12px;
    background: var(--hue-soft, var(--press));
    border-radius: 5px;
  }

  .note {
    display: -webkit-box;
    margin: 4px 0 0;
    overflow: hidden;
    font-size: 13px;
    line-height: 18px;
    white-space: pre-line;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }

  textarea {
    display: block;
    margin-top: 6px;
    background: var(--bg);
    border-color: var(--edge-line);
    field-sizing: content;
  }

  #note-help {
    margin: 4px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }

  .actions {
    display: none;
    flex: none;
    margin-block: -4px;
  }

  li:hover .actions {
    display: flex;
  }

  .quiet {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px;
    color: var(--muted-tint);
    font-size: 13px;
    border-radius: 7px;
  }

  .quiet:hover {
    color: var(--text);
    background: var(--press);
  }

  .undated {
    margin-top: 10px;
  }

  .none {
    margin: 0;
    padding: 4px 10px;
    color: var(--muted);
  }

  .empty {
    margin: 14vh 24px 0;
    color: var(--muted);
    text-align: center;
  }

  .empty h2 {
    color: var(--text);
  }

  .empty p {
    max-width: 44ch;
    margin: 2px auto 0;
  }

  @container (max-width: 520px) {
    li:hover .actions {
      display: none;
    }
  }
</style>
