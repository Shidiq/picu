<script lang="ts">
  import type { Page, Project, Sidebar, Status } from './backend.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { listed } from './list.ts'

  let {
    side,
    view,
    lists,
    query = $bindable(),
    status,
    mirror,
    agenda,
    kuliah,
    onshow,
    onsearch,
    onsearchkey,
    onstatus,
    ondialog,
  }: {
    side: Sidebar | null
    view: Page
    lists: readonly { kind: 'inbox' | 'today' | 'upcoming' | 'waiting' | 'all' | 'completed'; name: string }[]
    query: string
    status: Status
    /** Null while the Todoist mirror is off. */
    mirror: Status | null
    /** Null while tasks are not sent to Calendar. */
    agenda: Status | null
    /** Null while the lectures are off. */
    kuliah: Status | null
    onshow: (view: Page) => void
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

  const isOpen = (project: Project) => view.kind === 'project' && view.arg === project.id

  /** The state in a word or two; the reason is in the tooltip and in the details. */
  function word(status: Status): string {
    switch (status.state) {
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

{#snippet item(icon: IconName, name: string, count: number, open: boolean, to: Page, hue?: number)}
  <button class="nav" aria-current={open ? 'page' : undefined} onclick={() => onshow(to)}>
    <span class={['icon', hue === undefined || `tile hue${hue}`]}><Icon name={icon} size={hue === undefined ? 16 : 13} /></span>
    <span class="name">{name}</span>
    {#if count}<span class="count">{count}</span>{/if}
  </button>
{/snippet}

{#snippet heading(name: string, current: boolean, onclick: () => void)}
  <h2 class={{ closed: folded.includes(name) }}>
    <button class="page" aria-current={current ? 'page' : undefined} {onclick}>{name}</button>
    <button
      class="icon-button"
      aria-label="{folded.includes(name) ? 'Buka' : 'Tutup'} daftar {name}"
      aria-expanded={!folded.includes(name)}
      onclick={() => fold(name)}
    >
      <Icon name="down" size={14} />
    </button>
  </h2>
{/snippet}

<!-- A closed group still shows where you are. -->
{#snippet group(name: string, area: boolean, page: 'areas' | 'projects')}
  {@render heading(name, view.kind === page, () => onshow({ kind: page }))}
  {#each listed(side?.projects ?? [], area).filter((p) => !folded.includes(name) || isOpen(p)) as project (project.id)}
    {@render item(area ? 'area' : 'project', project.name, project.count, isOpen(project), { kind: 'project', arg: project.id }, project.hue)}
  {/each}
{/snippet}

<!-- A closed list still shows what needs attention. Syncing does not: it would make the sidebar jump. -->
{#snippet service(name: string, status: Status)}
  {#if !folded.includes('Koneksi') || status.state === 'offline' || status.state === 'failed'}<button
    class="service"
    title={status.state === 'failed' ? status.reason : 'Lihat status sinkronisasi'}
    onclick={onstatus}
  >
    <span class="name">{name}</span>
    <span class="state">{word(status)}</span>
    <span class="dot {status.state}"></span>
  </button>{/if}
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
    {#if kuliah}{@render item('lectures', 'Kuliah', 0, view.kind === 'lectures', { kind: 'lectures', week: 0 })}{/if}
    {@render group('Area', true, 'areas')}
    {@render group('Proyek', false, 'projects')}
  </nav>
  <section aria-label="Aplikasi terhubung">
    {@render heading('Koneksi', false, onstatus)}
    {@render service('Notion', status)}
    <!-- Only what is switched on. The switches are in the settings. -->
    {#if mirror}{@render service('Todoist', mirror)}{/if}
    {#if agenda}{@render service('Google Calendar', agenda)}{/if}
    {#if kuliah}{@render service('Kuliah', kuliah)}{/if}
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
    right: -6px;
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
    color: light-dark(#3d3d3a, #d3d0c8);
    border-radius: 8px;
  }

  .icon {
    display: grid;
    flex: none;
    place-items: center;
    width: 20px;
    height: 20px;
  }

  .icon.tile {
    border-radius: 6px;
  }

  .nav:hover,
  .service:hover {
    background: var(--press);
  }

  .nav[aria-current] {
    color: var(--text);
    background: var(--press);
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
    display: flex;
    align-items: center;
    margin: 16px 0 2px;
    font-size: 12px;
    font-weight: 500;
    line-height: 16px;
  }

  section h2 {
    margin-top: 0;
  }

  .page {
    flex: 1;
    padding: 5px 10px;
    color: var(--muted);
    border-radius: 7px;
  }

  .page:hover {
    color: var(--text);
    background: var(--press);
  }

  .page[aria-current] {
    color: var(--text);
    background: var(--press);
  }

  h2 .icon-button {
    width: 24px;
    height: 24px;
    margin: 0 2px;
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
    padding: 8px 12px max(8px, env(safe-area-inset-bottom));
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
    background: currentColor;
    border-radius: 50%;
  }

  .offline {
    color: var(--muted);
  }

  .synced {
    color: var(--done);
  }

  .pending {
    color: var(--low);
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

  @media (hover: none) {
    .drag {
      height: 12px;
    }

    .nav {
      padding-block: 9px;
    }

    .service {
      height: 36px;
    }
  }

  @media (max-width: 559px) {
    .resize {
      display: none;
    }
  }

  @container (max-width: 210px) {
    .service {
      gap: 5px;
      padding: 0 6px;
      font-size: 12px;
    }
  }
</style>
