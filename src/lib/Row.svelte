<script lang="ts">
  import type { Project, Task } from './backend.ts'
  import { label } from './dates.ts'
  import Icon from './Icon.svelte'

  let {
    task,
    current,
    today,
    projects,
    priorities,
    dated,
    within,
    ontoggle,
    onselect,
    onedit,
  }: {
    task: Task
    current: boolean
    today: string
    projects: Map<string, Project>
    priorities: string[]
    /** The heading above already says the date. */
    dated: boolean
    /** The project whose list this is, which needs no repeating. */
    within: string | null
    ontoggle: () => void
    onselect: () => void
    onedit: () => void
  } = $props()

  const rank = $derived(task.priority ? priorities.indexOf(task.priority) : -1)
  const names = $derived(task.projects.filter((id) => id !== within).map((id) => projects.get(id)?.name ?? 'Proyek tidak terbaca').join(', '))
  const parent = $derived(task.nested ? null : task.parent_title)
  const due = $derived(task.date && [!dated && label(task.date, today), task.time].filter(Boolean).join(' '))
  const overdue = $derived(!task.complete && task.date !== null && task.date < today)
</script>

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
    class="check rank{rank}"
    role="checkbox"
    aria-checked={task.complete}
    aria-label="{task.title}{task.priority ? `, prioritas ${task.priority}` : ''}"
    title={task.priority ? `Prioritas ${task.priority}` : undefined}
    tabindex="-1"
    onclick={(event) => (event.stopPropagation(), ontoggle())}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 7.6l3.4 3.6L17.6-.8" /></svg>
  </button>
  <span class="text">
    <span class="title">{task.title || 'Tanpa judul'}</span>
    {#if parent || names}
      <span class="place">
        {#if parent}<span title="Bagian dari {parent}">↳ {parent}</span>{/if}
        {#if names}<span>{names}</span>{/if}
      </span>
    {/if}
  </span>
  {#if task.steps[1]}
    <span class="due" title="Sub task selesai" aria-label="{task.steps[0]} dari {task.steps[1]} sub task selesai">{task.steps[0]}/{task.steps[1]}</span>
  {/if}
  {#if task.repeats && !task.complete}<span class="due repeats"><Icon name="repeat" size={12} />{task.repeats}</span>{/if}
  {#if due}<span class={['due', { overdue }]}>{due}</span>{/if}
</li>

<style>
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 32px;
    padding: 4px 8px;
    border-radius: 8px;
  }

  .nested {
    padding-left: 36px;
  }

  li:hover {
    background: var(--hover);
  }

  .current,
  .current:hover {
    background: var(--select);
  }

  .check {
    position: relative;
    flex: none;
    width: 16px;
    height: 16px;
    color: var(--muted);
    border: 1.5px solid currentColor;
    border-radius: 4px;
    transition: transform 120ms var(--ease);
  }

  /* The whole height of the row, up to the title, hits the checkbox. */
  .check::before {
    content: '';
    position: absolute;
    inset: -8px;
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
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0;
  }

  .check:hover path {
    opacity: 0.5;
  }

  .complete .check {
    color: var(--accent);
    background: none;
  }

  .complete .check path {
    opacity: 1;
  }

  .rank0,
  .rank1,
  .rank2 {
    border-width: 2px;
    background: color-mix(in srgb, currentColor 14%, transparent);
  }

  .rank0 {
    color: var(--high);
  }

  .rank1 {
    color: var(--medium);
  }

  .rank2 {
    color: var(--low);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .title,
  .place {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .complete .title {
    color: var(--muted);
  }

  .place,
  .due {
    color: var(--muted);
    font-size: 12px;
    line-height: 16px;
  }

  .place > span + span {
    margin-left: 8px;
  }

  .due {
    flex: none;
    font-variant-numeric: tabular-nums;
  }

  .repeats {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .overdue {
    color: var(--high);
  }
</style>
