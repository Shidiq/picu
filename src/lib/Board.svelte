<script lang="ts">
  // Today by status. A card is dropped anywhere in a column; the order inside one belongs to the list.
  import type { Snippet } from 'svelte'
  import type { Task } from './backend.ts'
  import { DONE, type Column } from './list.ts'

  let {
    columns,
    card,
    onselect,
    onput,
  }: {
    columns: Column[]
    card: Snippet<[Task]>
    /** Pressing a card gives it the focus, so it has to be the current one even if the drag comes to nothing. */
    onselect: (task: Task) => void
    onput: (task: Task, status: string) => void
  } = $props()

  let dragged = $state.raw<Task | null>(null)
  /** The column that would take the card. */
  let over = $state.raw<string | null>(null)

  function start(event: DragEvent) {
    const id = (event.target as HTMLElement).dataset?.id
    dragged = columns.flatMap((c) => c.rows).find((task) => task.id === id) ?? null
    if (!dragged) return
    // WebKit starts no drag without data.
    event.dataTransfer!.setData('text/plain', dragged.title)
    onselect(dragged)
  }

  function hover(event: DragEvent) {
    if (!dragged) return
    const under = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-column]') : null
    const column = under && columns[Number(under.dataset.column)]
    over = column?.target && column.status !== dragged.status ? column.status : null
    if (!over) return
    event.preventDefault()
    event.dataTransfer!.dropEffect = 'move'
  }

  function drop(event: DragEvent) {
    if (!dragged) return
    event.preventDefault()
    if (over) onput(dragged, over)
    end()
  }

  function end() {
    dragged = null
    over = null
  }
</script>

<svelte:window ondragover={hover} ondrop={drop} ondragend={end} />

<div class="board" role="group" aria-label="Papan status" ondragstart={start}>
  {#each columns as column, at (column.status)}
    <section data-column={at} class={{ over: over !== null && over === column.status, closed: dragged && !column.target }}>
      <h2>{column.name}{#if column.status !== DONE}<span>{column.rows.length}</span>{/if}</h2>
      <ul aria-label={column.name}>
        {#each column.rows as task (task.id)}{@render card(task)}{/each}
      </ul>
      {#if column.status === DONE}<p>Lepas tugas di sini untuk menyelesaikannya.</p>{/if}
    </section>
  {/each}
</div>

<style>
  .board {
    display: grid;
    grid-auto-columns: minmax(180px, 1fr);
    grid-auto-flow: column;
    gap: 10px;
    /* Short columns stay easy to hit. */
    min-height: 60vh;
    margin: 0 10px;
  }

  section {
    min-width: 0;
    padding: 6px;
    background: var(--side);
    border: 1px solid transparent;
    border-radius: 12px;
  }

  .over {
    background: var(--select);
    border-color: var(--select-line);
  }

  .closed {
    opacity: 0.5;
  }

  h2 {
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 2px 6px 6px;
    font-size: 14px;
    font-weight: 600;
    line-height: 24px;
  }

  h2 span {
    color: var(--muted-tint);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  ul {
    display: grid;
    /* Without the zero, a long project name widens the cards past their column. */
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  p {
    margin: 0;
    padding: 0 6px;
    color: var(--muted-tint);
    font-size: 13px;
    line-height: 18px;
  }
</style>
