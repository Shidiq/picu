<script lang="ts">
  import { call, type Command, type Parsed, type Task } from './backend.ts'

  let {
    task,
    statuses,
    tags,
    onsave,
    onclose,
  }: {
    task: Task
    statuses: string[]
    tags: string[]
    onsave: (command: Command) => void
    onclose: () => void
  } = $props()

  // The form keeps its own copy; the list may refresh underneath it.
  // svelte-ignore state_referenced_locally
  const original = $state.snapshot(task)
  let title = $state(original.title)
  let note = $state(original.note)
  let status = $state(original.status ?? '')
  let repeat = $state(original.repeats)
  /** Checked while typing, so saving can refuse without closing the form. */
  let repeatOk = $state(true)
  // svelte-ignore state_referenced_locally
  let checked = repeat
  let chosen = $state([...original.tags])
  let dialog: HTMLDialogElement

  // Options that are not in the schema stay selectable instead of vanishing.
  const withCurrent = (options: string[], current: string[]) => [
    ...options,
    ...current.filter((c) => c && !options.includes(c)),
  ]

  $effect(() => dialog.showModal())

  async function checkRepeat() {
    const text = repeat
    let ok = !text.trim() || text === original.repeats
    if (!ok) {
      const { title, time, recurrence } = await call<Parsed>({ cmd: 'parse', text, ignored: [], caret: 0 })
      ok = !!recurrence && !title && !time
    }
    if (text !== repeat) return
    checked = text
    repeatOk = ok
  }

  function save(event?: Event) {
    event?.preventDefault()
    // Enter came before the last check returned.
    if (checked !== repeat) return void checkRepeat().then(() => checked === repeat && save())
    if (!title.trim() || !repeatOk) return
    const same = chosen.length === original.tags.length && chosen.every((t) => original.tags.includes(t))
    onsave({
      cmd: 'update',
      id: original.id,
      title: title === original.title ? undefined : title,
      note: note === original.note ? undefined : note,
      status: status === (original.status ?? '') ? undefined : status,
      tags: same ? undefined : $state.snapshot(chosen),
      repeat: repeat === original.repeats ? undefined : repeat,
    })
    onclose()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && event.metaKey) save(event)
  }
</script>

<dialog bind:this={dialog} {onclose} {onkeydown} aria-label="Edit task">
  <form onsubmit={save}>
    <label>Judul <input type="text" bind:value={title} required autocomplete="off" /></label>
    <label>Catatan <textarea rows="4" bind:value={note}></textarea></label>
    <label>
      Status
      <select bind:value={status}>
        {#each withCurrent(statuses, [original.status ?? '']) as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <label>
      Berulang
      <input type="text" bind:value={repeat} placeholder="tiap senin, setiap 2 minggu, tiap tanggal 5" autocomplete="off" oninput={checkRepeat} aria-invalid={!repeatOk} aria-describedby="repeat-error" />
      {#if !repeatOk}
        <span id="repeat-error" class="error">Tidak dikenali. Contoh: tiap senin, setiap 2 minggu, tiap tanggal 5.</span>
      {/if}
    </label>
    <fieldset>
      <legend>Tags</legend>
      {#each withCurrent(tags, original.tags) as tag (tag)}
        <label class="tag"><input type="checkbox" value={tag} bind:group={chosen} /> {tag}</label>
      {:else}
        <span class="none">Belum ada tag di Notion.</span>
      {/each}
    </fieldset>
    <footer>
      <button type="button" class="button" onclick={onclose}>Batal</button>
      <button type="submit" class="button primary">Simpan</button>
    </footer>
  </form>
</dialog>

<style>
  form {
    display: grid;
    gap: 12px;
    padding: 16px;
  }

  label {
    display: grid;
    gap: 4px;
    color: var(--muted);
  }

  label > :global(*) {
    color: var(--text);
  }

  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 4px;
    color: var(--muted);
  }

  .tag {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--text);
  }

  .tag input {
    width: auto;
    margin: 0;
    accent-color: var(--accent);
  }

  label > .error {
    color: var(--high);
    font-size: 12px;
  }

  .none {
    color: var(--muted);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
