<script lang="ts">
  import { call, type Command, type Task } from './backend.ts'
  import Icon from './Icon.svelte'

  let {
    parent,
    count = $bindable(),
    onchange,
  }: {
    parent: string
    /** How many there are. */
    count: number
    onchange: () => void
  } = $props()

  let steps = $state.raw<Task[]>([])
  let text = $state('')
  let error = $state('')
  let adding = false
  let field: HTMLInputElement

  /** Runs a change, then reloads this list and the one behind the form. */
  async function run(command?: Command): Promise<boolean> {
    try {
      if (command) await call(command)
      steps = await call<Task[]>({ cmd: 'subtasks', id: parent })
      count = steps.length
      error = ''
      if (command) onchange()
      return true
    } catch (reason) {
      error = String(reason)
      return false
    }
  }

  export const typed = () => !!text.trim()

  export async function add(): Promise<boolean> {
    // Enter twice must not add it twice.
    if (adding) return false
    adding = true
    const line = text
    const added = await run({ cmd: 'add', text: line, ignored: [], view: { kind: 'inbox' }, parent })
    if (added && text === line) text = ''
    adding = false
    field?.scrollIntoView({ block: 'nearest' })
    return added
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== 'Enter' || event.isComposing || event.metaKey || !typed()) return
    event.preventDefault()
    add()
  }

  run()
</script>

<div class="row" role="group" aria-labelledby="steps-label">
  <span id="steps-label"><Icon name="steps" />Subtugas</span>
  <div>
    {#if steps.length}
      <ul>
        {#each steps as step (step.id)}
          <li>
            <label class={{ complete: step.complete }}>
              <input
                type="checkbox"
                checked={step.complete}
                onchange={() => run({ cmd: step.complete ? 'reopen' : 'complete', id: step.id })}
              />
              <span>{step.title}</span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
    <input
      type="text"
      aria-label="Tambah subtugas"
      aria-invalid={!!error}
      aria-describedby="subtask-error"
      placeholder="Tulis subtugas, lalu Enter"
      autocomplete="off"
      bind:this={field}
      bind:value={text}
      {onkeydown}
    />
    {#if error}<p id="subtask-error" role="alert">{error}</p>{/if}
  </div>
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
  }

  #steps-label {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    color: var(--muted-tint);
    line-height: 32px;
  }

  ul {
    margin: 0 0 4px;
    padding: 0;
    list-style: none;
  }

  label {
    display: flex;
    align-items: start;
    gap: 8px;
    padding: 4px 8px;
    border-radius: 6px;
  }

  label:hover {
    background: var(--hover);
  }

  label input {
    flex: none;
    width: auto;
    min-height: 0;
    margin: 3px 0 0;
    accent-color: var(--accent);
  }

  label span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .complete span {
    color: var(--muted);
    text-decoration: line-through;
  }

  p {
    margin: 4px 0 0;
    color: var(--danger);
    font-size: 12px;
  }
</style>
