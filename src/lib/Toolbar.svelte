<script lang="ts">
  import type { Project, Task } from './backend.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { NO_FILTER, type Due, type Filter, type Layout, type Sort } from './list.ts'
  import Menu, { type Group } from './Menu.svelte'

  let {
    tasks,
    filter,
    sort,
    layout,
    layouts,
    order,
    projects,
    priorities,
    onfilter,
    onsort,
    onlayout,
  }: {
    /** Everything in the list, before filtering. */
    tasks: Task[]
    filter: Filter
    sort: Sort
    layout: Layout
    /** What this list can be shown as. */
    layouts: readonly { kind: Layout; name: string; icon: IconName }[]
    /** What the list is sorted by on its own. */
    order: string
    projects: Map<string, Project>
    priorities: string[]
    onfilter: (filter: Filter) => void
    onsort: (sort: Sort) => void
    onlayout: (layout: Layout) => void
  } = $props()

  const filtered = $derived(!!(filter.priority || filter.due || filter.place))

  /** Only what occurs in this list, and the choice itself, which may have just left it. */
  const places = $derived.by((): Group[] => {
    const used = new Set(tasks.flatMap((t) => [...t.projects, ...t.tags.map((tag) => `@${tag}`)]))
    if (filter.place) used.add(filter.place)
    const ids = [...used]
    const named = (area: boolean) =>
      [...projects.values()].filter((p) => p.area === area && used.has(p.id)).map((p) => ({ value: p.id, name: p.name }))
    const groups = [
      { label: 'Area', options: named(true) },
      { label: 'Proyek', options: named(false) },
      { label: 'Tag', options: ids.filter((id) => id.startsWith('@')).sort().map((id) => ({ value: id, name: id })) },
    ]
    return [{ options: [{ value: '', name: 'Semua kategori' }] }, ...groups.filter((g) => g.options.length)]
  })
</script>

<div class="toolbar" role="group" aria-label="Saring dan urutkan">
  <button class="reset" aria-pressed={!filtered} onclick={() => onfilter(NO_FILTER)}>Semua</button>
  <Menu
    name="Prioritas"
    value={filter.priority}
    groups={[
      { options: [{ value: '', name: 'Semua prioritas' }] },
      { label: 'Prioritas', options: [...priorities.map((p) => ({ value: p, name: p })), { value: 'none', name: 'Tanpa prioritas' }] },
    ]}
    onpick={(priority) => onfilter({ ...filter, priority })}
  />
  <Menu
    name="Deadline"
    value={filter.due}
    groups={[
      { options: [{ value: '', name: 'Semua deadline' }] },
      {
        label: 'Deadline',
        options: [
          { value: 'overdue', name: 'Terlambat' },
          { value: 'today', name: 'Hari ini' },
          { value: 'week', name: '7 hari ke depan' },
          { value: 'later', name: 'Setelah itu' },
          { value: 'none', name: 'Tanpa tanggal' },
        ],
      },
    ]}
    onpick={(due) => onfilter({ ...filter, due: due as Due })}
  />
  <Menu name="Kategori" value={filter.place} groups={places} onpick={(place) => onfilter({ ...filter, place })} />
  <span class="space"></span>
  {#if layout !== 'calendar'}
    <Menu
      name="Urutkan"
      icon="sort"
      value={sort}
      fallback="default"
      groups={[
        {
          options: [
            { value: 'default', name: order },
            { value: 'priority', name: 'Prioritas' },
            { value: 'title', name: 'Judul' },
          ],
        },
      ]}
      onpick={(to) => onsort(to as Sort)}
    />
  {/if}
  <div class="layout" role="group" aria-label="Tampilan">
    {#each layouts as { kind, name, icon } (kind)}
      <button aria-label={name} title="{name}  C" aria-pressed={layout === kind} onclick={() => onlayout(kind)}>
        <Icon name={icon} />
      </button>
    {/each}
  </div>
</div>

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  .space {
    flex: 1;
  }

  .reset {
    height: 28px;
    padding: 0 10px;
    color: var(--muted-tint);
    font-size: 13px;
    border-radius: 7px;
  }

  .reset:hover {
    color: var(--text);
    background: var(--hover);
  }

  .reset[aria-pressed='true'] {
    color: var(--text);
    background: var(--fill);
    font-weight: 500;
  }

  .layout {
    display: flex;
    gap: 2px;
    margin-left: 4px;
    padding: 2px;
    background: var(--fill);
    border-radius: 8px;
  }

  .layout button {
    display: grid;
    place-items: center;
    width: 30px;
    height: 24px;
    color: var(--muted-tint);
    border-radius: 6px;
  }

  .layout button:hover {
    color: var(--text);
  }

  .layout button[aria-pressed='true'] {
    color: var(--text);
    background: light-dark(#ffffff, #48443e);
    box-shadow: 0 0 0 0.5px rgb(0 0 0 / 0.08), 0 1px 2px rgb(0 0 0 / 0.12);
  }
</style>
