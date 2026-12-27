<script lang="ts">
  import type { Project, Sidebar, Status, View } from './backend.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    side,
    view,
    lists,
    query = $bindable(),
    status,
    mirror,
    agenda,
    onshow,
    onsearch,
    onsearchkey,
    onstatus,
    ondialog,
  }: {
    side: Sidebar | null
    view: View
    lists: readonly { kind: 'inbox' | 'today' | 'upcoming' | 'waiting' | 'all' | 'completed'; name: string }[]
    query: string
    status: Status
    /** Null while the Todoist mirror is off. */
    mirror: Status | null
    /** Null while tasks are not sent to Calendar. */
    agenda: Status | null
    onshow: (view: View) => void
    onsearch: () => void
    onsearchkey: (event: KeyboardEvent) => void
    onstatus: () => void
    ondialog: (kind: 'settings' | 'tutorial') => void
  } = $props()

  const DEFAULT_WIDTH = 272
  const MIN_WIDTH = 200

  /** Chosen width. The CSS shows less of it when the window is too narrow. */
  let width = $state(Number(localStorage.getItem('sidebar')) || DEFAULT_WIDTH)
  /** Names of the closed groups. */
  let folded = $state.raw<string[]>((localStorage.getItem('folded') ?? '').split(',').filter(Boolean))
  let search: HTMLInputElement

  $effect(() => document.documentElement.style.setProperty('--sidebar-chosen', `${width}px`))

  export function focusSearch(select = false) {
    search.focus()
    if (select) search.select()
  }

  export const blurSearch = () => search.blur()

  /** Keeps 360px for the list, like `--sidebar` in app.css. */
  function resize(to: number) {
    width = Math.round(Math.max(MIN_WIDTH, Math.min(to, innerWidth - 360)))
    localStorage.setItem('sidebar', String(width))
  }

  function onresizekey(event: KeyboardEvent & { currentTarget: HTMLElement }) {
    const step = { ArrowLeft: -16, ArrowRight: 16 }[event.key]
    if (!step) return
    event.preventDefault()
    resize(event.currentTarget.parentElement!.offsetWidth + step)
  }

  function fold(name: string) {
    folded = folded.includes(name) ? folded.filter((n) => n !== name) : [...folded, name]
    localStorage.setItem('folded', folded.join())
  }

  const listed = (area: boolean) =>
    side?.projects.filter((p) => p.area === area && (!p.complete || p.count)) ?? []
  const isOpen = (project: Project) => view.kind === 'project' && view.arg === project.id

  /** The state in a word or two; the reason is in the tooltip and in the details. */
  function word(status: Status | null): string {
    switch (status?.state) {
      case undefined:
        return 'Nonaktif'
      case 'synced':
        return 'Terhubung'
      case 'pending':
        return status.count ? `${status.count} menunggu` : 'Menyinkronkan'
      case 'offline':
        return status.count ? `Offline, ${status.count} menunggu` : 'Offline'
      case 'failed':
        return 'Gagal'
    }
  }
</script>

{#snippet item(icon: IconName, name: string, count: number, open: boolean, to: View)}
  <button class="nav" aria-current={open ? 'page' : undefined} onclick={() => onshow(to)}>
    <Icon name={icon} />
    <span class="name">{name}</span>
    {#if count}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

{#snippet group(name: string, area: boolean)}
  {#if listed(area).length}
    <h2>
      <button class={{ closed: folded.includes(name) }} aria-expanded={!folded.includes(name)} onclick={() => fold(name)}>
        {name}<Icon name="down" size={14} />
      </button>
    </h2>
    <!-- A closed group still shows where you are. -->
    {#each listed(area).filter((p) => !folded.includes(name) || isOpen(p)) as project (project.id)}
      {@render item(area ? 'area' : 'project', project.name, project.count, isOpen(project), { kind: 'project', arg: project.id })}
    {/each}
  {/if}
{/snippet}

{#snippet service(name: string, status: Status | null)}
  <button
    class="service"
    title={status?.state === 'failed' ? status.reason : status ? 'Lihat status sinkronisasi' : 'Aktifkan di Pengaturan'}
    onclick={() => (status ? onstatus() : ondialog('settings'))}
  >
    <span class="name">{name}</span>
    <span class="state">{word(status)}</span>
    <span class="dot {status?.state ?? 'off'}"></span>
  </button>
{/snippet}

<aside>
  <div class="drag" data-tauri-drag-region></div>
  <div class="search">
    <Icon name="search" />
    <input
      type="search"
      aria-label="Cari tugas"
      placeholder="Cari tugas"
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
    {#each lists as { kind, name } (kind)}
      {@render item(kind, name, kind === 'completed' ? 0 : (side?.counts[kind] ?? 0), view.kind === kind, { kind })}
    {/each}
    {@render group('Area', true)}
    {@render group('Proyek', false)}
  </nav>
  <section aria-label="Aplikasi terhubung">
    {@render service('Notion', status)}
    {@render service('Todoist', mirror)}
    {@render service('Google Calendar', agenda)}
    <div class="tools">
      <button class="icon-button" aria-label="Pengaturan" title="Pengaturan  ⌘," onclick={() => ondialog('settings')}>
        <Icon name="settings" />
      </button>
      <button class="icon-button" aria-label="Bantuan" title="Bantuan" onclick={() => ondialog('tutorial')}>
        <Icon name="help" />
      </button>
    </div>
  </section>
  <!-- A focusable separator is a widget in ARIA; Svelte only knows the static kind. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="resize"
    role="separator"
    aria-orientation="vertical"
    aria-label="Lebar sidebar"
    aria-valuenow={width}
    aria-valuemin={MIN_WIDTH}
    tabindex="0"
    onpointerdown={(event) => {
      if (event.button !== 0) return
      event.preventDefault()
      event.currentTarget.setPointerCapture(event.pointerId)
    }}
    onpointermove={(event) => {
      if (event.currentTarget.hasPointerCapture(event.pointerId)) resize(event.clientX)
    }}
    ondblclick={() => resize(DEFAULT_WIDTH)}
    onkeydown={onresizekey}
  ></div>
</aside>

<style>
  aside {
    --muted: var(--muted-tint);
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 0;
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

  .search {
    position: relative;
    flex: none;
    margin: 0 12px;
    color: var(--muted);
  }

  .search > :global(svg) {
    position: absolute;
    top: 8px;
    left: 9px;
    pointer-events: none;
  }

  input {
    padding-left: 32px;
    color: var(--text);
    background: var(--bg);
    border-color: var(--line);
    appearance: none;
    -webkit-appearance: none;
  }

  .search kbd {
    position: absolute;
    top: 7px;
    right: 7px;
    min-width: 18px;
    font-size: 12px;
    line-height: 18px;
    text-align: center;
    background: var(--side);
    border-radius: 4px;
    pointer-events: none;
  }

  input:focus + kbd,
  input:not(:placeholder-shown) + kbd {
    display: none;
  }

  nav {
    flex: 1;
    min-height: 0;
    margin-top: 12px;
    padding: 0 12px 16px;
    overflow-y: auto;
  }

  .nav {
    display: flex;
    gap: 10px;
    width: 100%;
    padding: 5px 8px;
    border-radius: 7px;
  }

  .nav > :global(svg) {
    margin-top: 2px;
    color: var(--muted);
  }

  .nav:hover,
  .service:hover {
    background: var(--press);
  }

  .nav[aria-current] {
    background: var(--open);
    font-weight: 500;
  }

  .nav[aria-current] > :global(svg) {
    color: var(--accent);
  }

  /* A long project name takes a second line rather than losing its end. */
  .name {
    display: -webkit-box;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .count {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  h2 {
    margin: 18px 0 2px;
    font-size: 12px;
    font-weight: 600;
    line-height: 16px;
  }

  h2 button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    padding: 4px 8px;
    color: var(--muted);
    border-radius: 7px;
  }

  h2 button:hover {
    color: var(--text);
  }

  h2 :global(svg) {
    transition: transform 150ms var(--ease);
  }

  .closed :global(svg) {
    transform: rotate(-90deg);
  }

  section {
    container-type: inline-size;
    flex: none;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
  }

  .service {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 26px;
    padding: 0 8px;
    font-size: 13px;
    border-radius: 7px;
  }

  .service .name {
    display: block;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state {
    flex: none;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  /* The word next to it says the same. */
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    margin: 0 1px;
    border: 1.5px solid currentColor;
    border-radius: 50%;
  }

  .dot:not(.off) {
    background: currentColor;
  }

  .off,
  .offline {
    color: var(--muted);
  }

  .synced {
    color: var(--done);
  }

  .pending {
    color: var(--accent);
  }

  .failed,
  .service:has(.failed) .state {
    color: var(--danger);
  }

  .tools {
    display: flex;
    gap: 4px;
    margin-top: 6px;
  }

  @container (max-width: 210px) {
    .service {
      gap: 5px;
      padding: 0 6px;
      font-size: 12px;
    }
  }

  /* Leaves room for the lists in a very low window. */
  @media (max-height: 480px) {
    .service:has(.off) {
      display: none;
    }
  }
</style>
