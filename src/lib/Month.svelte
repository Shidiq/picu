<script lang="ts">
  // The open list as a month. Every task of a day is shown, so a busy week is a tall one.
  import type { Task } from './backend.ts'
  import { addMonths, longLabel, monthDays, monthLabel, shortLabel } from './dates.ts'
  import Icon from './Icon.svelte'
  import { deadline } from './list.ts'

  let {
    tasks,
    month,
    today,
    priorities,
    currentId,
    undated,
    onmonth,
    onselect,
    onedit,
    onundated,
  }: {
    /** Only tasks with a date. */
    tasks: Task[]
    /** `2026-12` */
    month: string
    today: string
    priorities: string[]
    currentId: string | null
    /** How many tasks of this list have no date. */
    undated: number
    onmonth: (month: string) => void
    onselect: (task: Task) => void
    onedit: (task: Task) => void
    onundated: () => void
  } = $props()

  const days = $derived(monthDays(month))
  const byDay = $derived(Map.groupBy(tasks, (t) => t.date!))
  const shown = $derived(days.some((day) => byDay.has(day)))
  const weekday = (day: string) => longLabel(day).slice(0, 3)
</script>

<div class="bar">
  <h2>{monthLabel(month)}</h2>
  {#if undated}<button class="quiet" onclick={onundated}>{undated} tanpa tanggal</button>{/if}
  <button class="quiet" disabled={month === today.slice(0, 7)} onclick={() => onmonth(today.slice(0, 7))}>Bulan ini</button>
  <button class="icon-button" aria-label="Bulan sebelumnya" title="Bulan sebelumnya" onclick={() => onmonth(addMonths(month, -1))}>
    <Icon name="previous" />
  </button>
  <button class="icon-button" aria-label="Bulan berikutnya" title="Bulan berikutnya" onclick={() => onmonth(addMonths(month, 1))}>
    <Icon name="next" />
  </button>
</div>
<div class="names" aria-hidden="true">
  {#each days.slice(0, 7) as day (day)}<span>{weekday(day)}</span>{/each}
</div>
<div class="grid">
  {#each days as day (day)}
    <section
      class={{ outside: !day.startsWith(month), today: day === today, empty: !byDay.has(day) }}
      aria-label={longLabel(day)}
    >
      <span class="day"><span class="narrow">{longLabel(day)}</span><span class="wide">{Number(day.slice(8))}</span></span>
      {#if byDay.has(day)}
        <ul>
          {#each byDay.get(day)! as task (task.id)}
            <!-- As in Row: the window handles the keys. -->
            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li
              data-id={task.id}
              class={{ current: task.id === currentId, complete: task.complete, overdue: !task.complete && deadline(task)! < today }}
              tabindex={task.id === currentId ? 0 : -1}
              aria-current={task.id === currentId}
              title={task.title}
              onclick={() => onselect(task)}
              ondblclick={() => onedit(task)}
            >
              {#if task.priority && task.priority === priorities[0] && !task.complete}
                <span class="flag" role="img" aria-label="Prioritas {task.priority}"><Icon name="flag" size={11} /></span>
              {/if}
              {#if task.time}<time>{task.time}</time>{/if}
              {#if task.until}<time>s.d. {shortLabel(task.until)}</time>{/if}
              {task.title || 'Tanpa judul'}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/each}
</div>
{#if !shown}<p>Tidak ada tugas bertanggal di {monthLabel(month)}.</p>{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    white-space: nowrap;
    align-items: center;
    gap: 4px;
    margin: 0 10px 8px;
  }

  h2 {
    flex: 1;
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    line-height: 24px;
  }

  .quiet {
    height: 28px;
    padding: 0 10px;
    color: var(--muted);
    font-size: 13px;
    border-radius: 7px;
  }

  .quiet:hover:enabled {
    color: var(--text);
    background: var(--hover);
  }

  .quiet:disabled {
    opacity: 0.5;
  }

  .names,
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    margin: 0 10px;
  }

  .names span {
    padding: 4px 8px;
    color: var(--muted);
    font-size: 12px;
  }

  .grid {
    gap: 1px;
    overflow: hidden;
    background: var(--line);
    border: 1px solid var(--line);
    border-radius: 10px;
  }

  section {
    min-width: 0;
    min-height: 92px;
    padding: 4px;
    background: var(--bg);
  }

  .outside {
    background: var(--side);
  }

  .outside .day {
    color: var(--muted);
  }

  .day {
    display: block;
    margin-bottom: 3px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .wide {
    display: inline-block;
    min-width: 22px;
    padding: 0 4px;
    line-height: 22px;
    text-align: center;
  }

  .narrow {
    display: none;
  }

  .today .wide {
    color: var(--on-accent);
    background: var(--accent);
    border-radius: 11px;
    font-weight: 600;
  }

  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: -webkit-box;
    padding: 2px 6px;
    overflow: hidden;
    overflow-wrap: anywhere;
    font-size: 12px;
    line-height: 16px;
    background: var(--fill);
    border: 1px solid transparent;
    border-radius: 5px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  li:hover,
  .current {
    background: var(--press);
  }

  .overdue {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .complete {
    color: var(--muted-tint);
    text-decoration: line-through;
  }

  .current {
    border-color: var(--muted);
  }

  .current:focus {
    background: var(--select);
    border-color: var(--select-line);
    outline: none;
  }

  time {
    color: var(--muted-tint);
    font-variant-numeric: tabular-nums;
  }

  .overdue time {
    color: inherit;
  }

  .flag {
    color: var(--high);
  }

  .flag :global(svg) {
    display: inline-block;
    vertical-align: -1px;
  }

  .flag :global(path) {
    fill: currentColor;
  }

  p {
    margin: 16px 10px 0;
    color: var(--muted);
  }

  /* A narrow column: seven cells would hide every title. In a narrow window the days with tasks form a list. */
  @container (max-width: 640px) {
    .names,
    .empty,
    .wide,
    .quiet:disabled {
      display: none;
    }

    .grid {
      display: block;
      background: none;
      border: 0;
      border-radius: 0;
    }

    section,
    .outside {
      min-height: 0;
      padding: 0 0 14px;
      background: none;
    }

    .narrow {
      display: inline;
      color: var(--muted);
    }

    .today .narrow {
      color: var(--accent);
      font-weight: 600;
    }

    li {
      padding: 6px 10px;
      font-size: 14px;
      line-height: 20px;
      border-radius: 7px;
    }
  }
</style>
