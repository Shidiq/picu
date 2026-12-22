<script lang="ts">
  import { call, type Command, type Parsed, type Task } from './backend.ts'
  import TagInput from './TagInput.svelte'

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
  let date = $state(original.date ?? '')
  let time = $state(original.time ?? '')
  let repeat = $state(original.repeats)
  /** Checked while typing, so saving can refuse without closing the form. */
  let repeatOk = $state(true)
  // svelte-ignore state_referenced_locally
  let checked = repeat
  let chosen = $state([...original.tags])
  let dialog: HTMLDialogElement
  let form: HTMLFormElement
  let dateField: HTMLInputElement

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

  function clearDue() {
    // A half-typed date is already empty to Svelte, so the field is cleared directly.
    dateField.value = date = time = ''
  }

  function save(event?: Event) {
    event?.preventDefault()
    // Cmd+Enter skips the browser's check. A half-typed date reads as empty and would clear the date.
    if (!form.reportValidity()) return
    // Enter came before the last check returned.
    if (checked !== repeat) return void checkRepeat().then(() => checked === repeat && save())
    if (!title.trim() || !repeatOk) return
    const same = chosen.length === original.tags.length && chosen.every((t) => original.tags.includes(t))
    const at = date ? time : ''
    const sameDue = date === (original.date ?? '') && at === (original.time ?? '')
    onsave({
      cmd: 'update',
      id: original.id,
      title: title === original.title ? undefined : title,
      note: note === original.note ? undefined : note,
      status: status === (original.status ?? '') ? undefined : status,
      tags: same ? undefined : $state.snapshot(chosen),
      due: sameDue ? undefined : { date: date || null, time: at || null },
      repeat: repeat === original.repeats ? undefined : repeat,
    })
    onclose()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && event.metaKey) save(event)
    else if (event.key === 'Escape' && event.target === dateField) {
      // Closes the calendar, which goes with the focus, instead of the whole form.
      event.preventDefault()
      dialog.focus()
    }
  }
</script>

<dialog bind:this={dialog} tabindex="-1" {onclose} {onkeydown} aria-label="Edit task">
  <form bind:this={form} onsubmit={save}>
    <label>Judul <input type="text" bind:value={title} required autocomplete="off" /></label>
    <label>Catatan <textarea rows="3" bind:value={note}></textarea></label>
    <label>
      Status
      <select bind:value={status}>
        {#each withCurrent(statuses, [original.status ?? '']) as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <fieldset class="due">
      <legend>Tenggat</legend>
      <input type="date" aria-label="Tanggal" max="9999-12-31" bind:this={dateField} bind:value={date} />
      <input type="time" aria-label="Jam" bind:value={time} disabled={!date} />
      <button type="button" class="button" aria-label="Hapus tenggat" onclick={clearDue}>Hapus</button>
    </fieldset>
    <label>
      Berulang
      <input type="text" bind:value={repeat} placeholder="tiap senin, setiap 2 minggu, tiap tanggal 5" autocomplete="off" oninput={checkRepeat} aria-invalid={!repeatOk} aria-describedby="repeat-error" />
      {#if !repeatOk}
        <span id="repeat-error" class="error">Tidak dikenali. Contoh: tiap senin, setiap 2 minggu, tiap tanggal 5.</span>
      {/if}
    </label>
    <fieldset>
      <legend>Tags</legend>
      <TagInput options={withCurrent(tags, original.tags)} bind:chosen />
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
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 4px;
    color: var(--muted);
  }

  .due {
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 8px;
  }

  .due > :disabled {
    opacity: 0.5;
  }

  label > .error {
    color: var(--high);
    font-size: 12px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
