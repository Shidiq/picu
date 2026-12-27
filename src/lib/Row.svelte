<script lang="ts">
  import type { Project, Task } from './backend.ts'
  import { label } from './dates.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    task,
    current,
    today,
    projects,
    priorities,
    within,
    ontoggle,
    onselect,
    onedit,
    ondate,
    onmove,
    onopen,
  }: {
    task: Task
    current: boolean
    today: string
    projects: Map<string, Project>
    priorities: string[]
    /** The project whose list this is, which needs no repeating. */
    within: string | null
    ontoggle: () => void
    onselect: () => void
    onedit: () => void
    ondate: () => void
    onmove: () => void
    onopen: () => void
  } = $props()

  const rank = $derived(task.priority ? priorities.indexOf(task.priority) : -1)
  const places = $derived(task.projects.filter((id) => id !== within).map((id) => projects.get(id)))
  const parent = $derived(task.nested ? null : task.parent_title)
  const due = $derived(task.date && [label(task.date, today), task.time].filter(Boolean).join(' '))
  const overdue = $derived(!task.complete && task.date !== null && task.date < today)
  const details = $derived(parent || places.length || task.steps[1] || (task.repeats && !task.complete) || task.tags.length)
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

<!-- The row is a focus stop; every action on it has a key handled by the window. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<li
  data-id={task.id}
  class={{ current, complete: task.complete, nested: task.nested }}
  tabindex={current ? 0 : -1}
  aria-current={current}
  onclick={onselect}
  ondblclick={onedit}
>
  <button
    class="check"
    role="checkbox"
    aria-checked={task.complete}
    aria-label={task.title}
    tabindex="-1"
    onclick={(event) => (event.stopPropagation(), ontoggle())}
    ondblclick={(event) => event.stopPropagation()}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 7.6l3.4 3.6L17.6-.8" /></svg>
  </button>
  <span class="text">
    <span class="title">{task.title || 'Tanpa judul'}</span>
    {#if details}
      <span class="details">
        {#if parent}<span title="Bagian dari {parent}">↳ {parent}</span>{/if}
        {#each places as place}
          <span><Icon name={place?.area ? 'area' : 'project'} size={13} />{place?.name ?? 'Proyek tidak terbaca'}</span>
        {/each}
        {#if task.steps[1]}<span>{task.steps[0]} dari {task.steps[1]} subtugas</span>{/if}
        {#if task.repeats && !task.complete}<span><Icon name="repeat" size={12} />{task.repeats}</span>{/if}
        {#if task.tags.length}<span>{task.tags.map((tag) => `@${tag}`).join(' ')}</span>{/if}
      </span>
    {/if}
  </span>
  <span class="actions">
    {@render action('calendar', 'Jadwalkan ulang', 'T', ondate)}
    {@render action('project', 'Pindahkan', 'M', onmove)}
    {@render action('edit', 'Edit', 'E', onedit)}
    {@render action('external', 'Buka di Notion', '⌘O', onopen)}
  </span>
  {#if due}<span class={['due', { overdue }]}>{due}</span>{/if}
  <span
    class="flag rank{rank}"
    role={task.priority ? 'img' : undefined}
    aria-label={task.priority ? `Prioritas ${task.priority}` : undefined}
    title={task.priority ? `Prioritas ${task.priority}` : undefined}
  >
    {#if task.priority}<Icon name="flag" />{/if}
  </span>
</li>

<style>
  li {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 44px;
    padding: 7px 10px;
    border: 1px solid transparent;
    border-radius: 9px;
  }

  /* A hairline between two rows, from the title on. A tinted row has edges of its own. */
  :global(li) + li::before {
    content: '';
    position: absolute;
    top: -1px;
    left: 40px;
    right: 10px;
    border-top: 1px solid var(--line);
  }

  li:hover::before,
  :global(li:hover) + li::before,
  .current::before,
  :global(.current) + li::before {
    visibility: hidden;
  }

  .nested {
    padding-left: 40px;
  }

  li.nested::before {
    left: 70px;
  }

  li:hover {
    --muted: var(--muted-tint);
    background: var(--hover);
  }

  .current,
  .current:hover {
    --muted: var(--muted-tint);
    background: var(--press);
  }

  /* Tinted while the keyboard acts on it. The tint and its edge are the focus mark. */
  .current:focus,
  .current:focus-within {
    background: var(--select);
    border-color: var(--select-line);
    outline: none;
  }

  .check {
    position: relative;
    flex: none;
    width: 18px;
    height: 18px;
    color: var(--muted);
    border: 1.5px solid currentColor;
    border-radius: 5px;
    transition: transform 120ms var(--ease);
  }

  /* The whole height of the row, up to the title, hits the checkbox. */
  .check::before {
    content: '';
    position: absolute;
    inset: -13px -10px;
  }

  .check:active {
    transform: scale(0.9);
    transition-duration: 0s;
  }

  /* The app's mark: the check leaves its box. */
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

  .check:hover {
    color: var(--done);
  }

  .check:hover path {
    opacity: 0.5;
  }

  .complete .check {
    color: var(--done);
  }

  .complete .check path {
    opacity: 1;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title {
    display: block;
    overflow: hidden;
    font-size: 15px;
    line-height: 20px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .complete .title {
    color: var(--muted);
    text-decoration: line-through;
    text-decoration-color: color-mix(in srgb, currentColor 50%, transparent);
  }

  li:has(.rank0):not(.complete) .title {
    font-weight: 500;
  }

  .details {
    display: flex;
    gap: 12px;
    margin-top: 1px;
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }

  .details > span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .details :global(svg) {
    display: inline-block;
    margin-right: 4px;
    vertical-align: -2px;
  }

  .actions {
    display: none;
    flex: none;
    margin-block: -4px;
  }

  li:hover .actions {
    display: flex;
  }

  .due {
    flex: none;
    color: var(--muted);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .overdue {
    padding: 1px 7px;
    color: var(--danger);
    background: var(--danger-soft);
    border-radius: 6px;
  }

  /* Always there, so that the dates of all rows end at one line. */
  .flag {
    flex: none;
    width: 16px;
    color: var(--priority);
  }

  .rank0 :global(path) {
    fill: currentColor;
  }

  .rank2,
  .complete .flag {
    color: var(--muted);
  }

  @container (max-width: 520px) {
    li:hover .actions {
      display: none;
    }
  }
</style>
