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
    ontoggle,
    onselect,
    onedit,
  }: {
    task: Task
    current: boolean
    today: string
    projects: Map<string, Project>
    priorities: string[]
    ontoggle: () => void
    onselect: () => void
    onedit: () => void
  } = $props()

  const rank = $derived(task.priority ? priorities.indexOf(task.priority) : -1)
  const names = $derived(task.projects.map((id) => projects.get(id)?.name ?? 'Proyek tidak terbaca').join(', '))
  const due = $derived(task.date && [label(task.date, today), task.time].filter(Boolean).join(' '))
  const overdue = $derived(!task.complete && task.date !== null && task.date < today)
</script>

<!-- The row is a focus stop; every action on it has a key handled by the window. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<li
  data-id={task.id}
  class={{ current, complete: task.complete }}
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
    <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 8.3l2.4 2.4 4.6-5" /></svg>
  </button>
  <span class="title">{task.title || 'Tanpa judul'}</span>
  {#if task.repeats && !task.complete}<span class="due repeats"><Icon name="repeat" size={12} />{task.repeats}</span>{/if}
  {#if due}<span class={['due', { overdue }]}>{due}</span>{/if}
  {#if names}<span class="project">{names}</span>{/if}
</li>

<style>
  li {
    display: flex;
    align-items: center;
    position: relative;
    gap: 10px;
    height: 34px;
    padding: 0 12px 0 10px;
    border-radius: 8px;
  }

  /* Lines up with the titles, and makes way for the selection. */
  li:not(:last-child)::after {
    content: '';
    position: absolute;
    right: 12px;
    bottom: 0;
    left: 37px;
    height: 1px;
    background: var(--line);
  }

  .current::after,
  li:has(+ :global(.current))::after {
    visibility: hidden;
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
    width: 17px;
    height: 17px;
    color: var(--muted);
    border: 1.5px solid currentColor;
    border-radius: 50%;
    transition: transform 120ms ease-out;
  }

  /* The whole height of the row, up to the title, hits the checkbox. */
  .check::before {
    content: '';
    position: absolute;
    inset: -10px;
  }

  .check:active {
    transform: scale(0.86);
    transition-duration: 0s;
  }

  .check path {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0;
  }

  .check:hover path,
  .complete .check path {
    opacity: 1;
  }

  .complete .check {
    background: currentColor;
  }

  .complete .check path {
    stroke: var(--bg);
  }

  .check svg {
    display: block;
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

  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .complete .title {
    color: var(--muted);
    text-decoration: line-through;
  }

  .due,
  .project {
    flex: none;
    color: var(--muted);
    font-size: 12px;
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

  .project {
    max-width: 24ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
