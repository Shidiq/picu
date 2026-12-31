<script lang="ts">
  import type { Project, Task } from './backend.ts'
  import { deadline, dueLabel } from './list.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    task,
    current,
    card = false,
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
    /** On the board: narrow, and it can be dragged. */
    card?: boolean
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
  const last = $derived(task.complete ? null : deadline(task))
  const when = $derived(!last ? '' : last < today ? 'late' : last === today ? 'now' : '')
  const due = $derived(dueLabel(task, today))
  const details = $derived(due || parent || places.length || task.steps[1] || (task.repeats && !task.complete) || task.tags.length)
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
  class={{ current, card, complete: task.complete, nested: task.nested }}
  draggable={card}
  tabindex={current ? 0 : -1}
  aria-current={current}
  onclick={onselect}
  ondblclick={onedit}
>
  <button
    class="check rank{rank}"
    role="checkbox"
    aria-checked={task.complete}
    aria-label="{task.title}{task.priority ? `, prioritas ${task.priority}` : ''}"
    title={task.priority ? `Prioritas ${task.priority}` : undefined}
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
        {#if due}<span class={['due', when]}>{due}</span>{/if}
        {#if parent}<span title="Bagian dari {parent}">↳ {parent}</span>{/if}
        {#each places as place}
          <span class="chip hue{place?.hue ?? ''}" title={place?.name}>{place?.name ?? 'Proyek tidak terbaca'}</span>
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
</li>

<style>
  li {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 38px;
    padding: 6px 10px;
    border: 1px solid transparent;
    border-radius: 9px;
  }

  @media (hover: none) {
    li {
      min-height: 44px;
    }
  }

  .nested {
    padding-left: 40px;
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
    color: light-dark(#8f8c80, #8b887e);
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

  /* A touch counts as hovering until the next one, over whatever has moved there. */
  @media (hover: hover) {
    .check:hover path {
      opacity: 0.5;
    }
  }

  .rank0,
  .rank1,
  .rank2 {
    background: color-mix(in srgb, currentColor 14%, transparent);
  }

  .rank0 {
    color: var(--high);
    border-width: 2px;
  }

  .rank1 {
    color: var(--medium);
  }

  .rank2 {
    color: var(--low);
  }

  .complete .check {
    background: none;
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
    font-size: 14px;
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
    gap: 8px;
    margin-top: 2px;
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

  /* Where nothing can hover they belong to the current row: iOS spends the first tap on what hovering reveals. */
  @media (hover: hover) {
    li:hover .actions {
      display: flex;
    }
  }

  @media (hover: none) {
    .current .actions {
      display: flex;
    }
  }

  /* The date and the area say most, so they give way last. */
  .details .due {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  .late {
    color: var(--danger);
  }

  .now {
    color: var(--done);
  }

  .details .chip {
    flex-shrink: 0.5;
    padding: 0 6px;
    color: var(--hue, var(--muted-tint));
    background: var(--hue-soft, var(--press));
    border-radius: 5px;
  }

  .card {
    align-items: flex-start;
    padding: 8px 10px;
    border-color: var(--line);
  }

  /* Also under the pointer, where the usual tint is the color of the column. The current card keeps its own. */
  .card:not(.current) {
    background: var(--sheet);
  }

  .card:hover:not(.current) {
    border-color: var(--edge-line);
  }

  /* On a card the tint alone is too faint in the dark, and the keys act on this one wherever the focus is. */
  .card.current {
    border-color: var(--select-line);
  }

  .card .check {
    margin-top: 1px;
  }

  .card .title {
    display: -webkit-box;
    overflow-wrap: anywhere;
    white-space: normal;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .card .details {
    flex-wrap: wrap;
    gap: 4px 8px;
  }

  /* Alone on its line, a factor below 1 would leave part of the excess outside the card. */
  .card .details .chip {
    flex-shrink: 1;
  }

  /* The buttons would cover the title. The keys and the edit form do the same. */
  .card:hover .actions,
  .card.current .actions {
    display: none;
  }

  @container (max-width: 520px) {
    li:hover .actions,
    .current .actions {
      display: none;
    }
  }
</style>
