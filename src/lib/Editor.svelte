<script lang="ts">
  import { call, type Choice, type Command, type Parsed, type Project, type Task } from './backend.ts'
  import Finder from './Finder.svelte'
  import Icon, { type IconName } from './Icon.svelte'
  import Subtasks from './Subtasks.svelte'
  import TagInput from './TagInput.svelte'

  let {
    task,
    statuses,
    priorities,
    projects,
    subtasks,
    tags,
    onsave,
    onchange,
    onopen,
    onclose,
  }: {
    task: Task
    statuses: string[]
    priorities: string[]
    projects: Map<string, Project>
    subtasks: boolean
    tags: string[]
    onsave: (command: Command) => void
    /** Subtasks are saved right away, without the rest of the form. */
    onchange: () => void
    onopen: () => void
    onclose: () => void
  } = $props()

  // The form keeps its own copy; the list may refresh underneath it.
  // svelte-ignore state_referenced_locally
  const original = $state.snapshot(task)
  let title = $state(original.title)
  let note = $state(original.note)
  let status = $state(original.status ?? '')
  let priority = $state(original.priority ?? '')
  let date = $state(original.date ?? '')
  let time = $state(original.time ?? '')
  let until = $state(original.until ?? '')
  let repeat = $state(original.repeats)
  /** Checked while typing, so saving can refuse without closing the form. */
  let repeatOk = $state(true)
  // svelte-ignore state_referenced_locally
  let checked = repeat
  let chosen = $state([...original.tags])
  let project = $state.raw(inProjects(original.projects))
  /** The parent as the form opened, unless it is gone. */
  const above: Choice | null =
    original.parent && original.parent_title !== null
      ? { id: original.parent, name: original.parent_title, hint: '', projects: [] }
      : null
  let parent = $state.raw(above)
  let count = $state(original.steps[1])
  let steps = $state<Subtasks>()
  let dialog: HTMLDialogElement
  let form: HTMLFormElement
  let dateField: HTMLInputElement
  let timeField: HTMLInputElement
  let untilField: HTMLInputElement

  // Options that are not in the schema stay selectable instead of vanishing.
  const withCurrent = (options: string[], current: string[]) => [
    ...options,
    ...current.filter((c) => c && !options.includes(c)),
  ]

  $effect(() => {
    dialog.showModal()
    // Otherwise the title has the focus, and its keyboard covers half of the form.
    if (matchMedia('(hover: none)').matches) dialog.focus()
  })

  /** Notion allows several projects. The field shows them all and replaces them with one. */
  function inProjects(ids: string[]): Choice | null {
    const names = ids.map((id) => projects.get(id)?.name ?? 'Proyek tidak terbaca')
    return ids.length ? { id: ids.join(), name: names.join(', '), hint: '', projects: ids } : null
  }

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
    date = time = until = ''
    // Something half-typed is already empty to Svelte, so the fields are cleared directly. WebKit judges a field before it
    // is empty and keeps calling it invalid, which stops the form from saving. The second time it looks again.
    const fields = [dateField, timeField, untilField]
    for (const field of [...fields, ...fields]) field.value = ''
  }

  function save(event?: Event) {
    event?.preventDefault()
    // Cmd+Enter skips the browser's check. A half-typed date reads as empty and would clear the date.
    if (!form.reportValidity()) return
    // Enter came before the last check returned.
    if (checked !== repeat) return void checkRepeat().then(() => checked === repeat && save())
    if (!title.trim() || !repeatOk) return
    // A subtask that was typed but not added yet belongs to what is being saved.
    if (steps?.typed()) return void steps.add().then((added) => added && save())
    const same = chosen.length === original.tags.length && chosen.every((t) => original.tags.includes(t))
    const at = date ? time : ''
    const last = date ? until : ''
    const sameDue = date === (original.date ?? '') && at === (original.time ?? '') && last === (original.until ?? '')
    onsave({
      cmd: 'update',
      id: original.id,
      title: title === original.title ? undefined : title,
      note: note === original.note ? undefined : note,
      status: status === (original.status ?? '') ? undefined : status,
      priority: priority === (original.priority ?? '') ? undefined : priority,
      tags: same ? undefined : $state.snapshot(chosen),
      projects: project?.id === inProjects(original.projects)?.id ? undefined : (project?.projects ?? []),
      parent: parent?.id === above?.id ? undefined : (parent?.id ?? ''),
      due: sameDue ? undefined : { date: date || null, time: at || null, end: last || null },
      repeat: repeat === original.repeats ? undefined : repeat,
    })
    onclose()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && event.metaKey) save(event)
    else if (event.key === 'Escape' && (event.target === dateField || event.target === untilField)) {
      // Closes the calendar, which goes with the focus, instead of the whole form.
      event.preventDefault()
      dialog.focus()
    }
  }
</script>

{#snippet name(icon: IconName, text: string)}
  <span class="name"><Icon name={icon} />{text}</span>
{/snippet}

<dialog bind:this={dialog} tabindex="-1" {onclose} {onkeydown} aria-label="Edit tugas">
  <form bind:this={form} onsubmit={save}>
    <input class="title" type="text" aria-label="Judul" placeholder="Judul" bind:value={title} required autocomplete="off" />
    <textarea class="note" rows="2" aria-label="Catatan" placeholder="Catatan" bind:value={note}></textarea>
    <Finder
      label="Proyek atau area"
      icon="project"
      placeholder="Inbox"
      bind:value={project}
      find={(query) => call<Choice[]>({ cmd: 'find_project', query })}
    />
    <!-- Subtasks go one level deep. -->
    {#if subtasks && !count}
      <Finder
        label="Tugas induk"
        icon="steps"
        placeholder="Cari tugas"
        bind:value={parent}
        find={(query) => call<Choice[]>({ cmd: 'find_parent', id: original.id, query })}
        onpick={(choice) => (project = inProjects(choice.projects))}
      />
    {/if}
    {#if subtasks && !above && !parent}
      <Subtasks bind:this={steps} bind:count parent={original.id} {onchange} />
    {/if}
    <label class="row">
      {@render name('status', 'Status')}
      <select bind:value={status}>
        {#each withCurrent(statuses, [original.status ?? '']) as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <label class="row">
      {@render name('flag', 'Prioritas')}
      <select bind:value={priority}>
        <option value="">Tanpa prioritas</option>
        {#each withCurrent(priorities, [original.priority ?? '']) as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <div class="row" role="group" aria-labelledby="due-label">
      <div id="due-label">{@render name('calendar', until ? 'Mulai' : 'Deadline')}</div>
      <div class="due">
        <span class={['field', { empty: !date }]}>
          <input type="date" aria-label="Tanggal" max="9999-12-31" bind:this={dateField} bind:value={date} />
          <span class="nothing" aria-hidden="true">Tanpa deadline</span>
        </span>
        <span class={['field', { empty: !time }]}>
          <input type="time" aria-label="Jam" bind:this={timeField} bind:value={time} disabled={!date || (!!until && !time)} />
          <span class="nothing" aria-hidden="true">Tanpa jam</span>
        </span>
        <button type="button" class="button" aria-label="Hapus deadline" onclick={clearDue}>Hapus</button>
      </div>
    </div>
    <!-- A range has whole days: a time and a last day exclude each other, so that neither goes missing unseen. -->
    <label class="row">
      {@render name('calendar', 'Sampai')}
      <span class={['field', { empty: !until }]}>
        <input type="date" min={date} max="9999-12-31" bind:this={untilField} bind:value={until} disabled={!date || !!time} />
        <span class="nothing" aria-hidden="true">Tanpa rentang</span>
      </span>
    </label>
    <label class="row">
      {@render name('repeat', 'Berulang')}
      <input type="text" bind:value={repeat} placeholder="Contoh: tiap senin, setiap 2 minggu" autocomplete="off" oninput={checkRepeat} aria-invalid={!repeatOk} aria-describedby="repeat-error" />
      {#if !repeatOk}
        <span id="repeat-error" class="error">Tidak dikenali. Contoh: tiap senin, setiap 2 minggu, tiap tanggal 5.</span>
      {/if}
    </label>
    <div class="row top" role="group" aria-labelledby="tags-label">
      <div id="tags-label">{@render name('tag', 'Tags')}</div>
      <div><TagInput options={withCurrent(tags, original.tags)} bind:chosen /></div>
    </div>
    <footer>
      <button type="button" class="button open" onclick={onopen}>Buka di Notion</button>
      <button type="button" class="button" onclick={onclose}>Batal</button>
      <button type="submit" class="button primary">Simpan</button>
    </footer>
  </form>
</dialog>

<style>
  dialog {
    width: min(520px, calc(100vw - 32px));
    max-height: calc(100vh - 64px);
    margin-top: 32px;
  }

  form {
    --label: 150px;
    display: grid;
    gap: 4px;
    padding: 18px 20px 16px;
  }

  /* Values read as text until they are pointed at or edited. */
  form :global(:is(input:not([type='checkbox']), select)) {
    background: none;
  }

  .row :global(:is(input:not([type='checkbox']), select):is(:hover, :focus)),
  form :global(input[role='combobox']:is(:hover, :focus)) {
    background: var(--fill);
  }

  .name {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--muted-tint);
    line-height: 32px;
  }

  /* Written on the card itself, like on paper. The caret shows the focus. */
  .title,
  .note {
    padding-inline: 0;
    background: none;
    border: 0;
    border-radius: 0;
    outline: none;
  }

  .title {
    font-size: 18px;
    font-weight: 600;
    line-height: 24px;
  }

  .note,
  .note:focus {
    margin-bottom: 8px;
    background: none;
    border-bottom: 1px solid var(--line);
  }

  .row {
    display: grid;
    grid-template-columns: var(--label) minmax(0, 1fr);
    align-items: center;
  }

  .top {
    align-items: start;
  }

  .due {
    display: grid;
    grid-template-columns: 1fr 1fr auto;
    gap: 8px;
  }

  .field {
    display: grid;
  }

  .field > * {
    grid-area: 1 / 1;
  }

  .field:has(:disabled) {
    opacity: 0.5;
  }

  /* WebKit draws today and 12:30 in empty fields, which reads as a deadline that is not there. While a field is being
     edited, or holds something half-typed, its own text must show. */
  .nothing {
    display: none;
    align-self: center;
    padding-left: 9px;
    color: var(--muted-tint);
    pointer-events: none;
  }

  .empty:not(:focus-within, :has(:invalid)) .nothing {
    display: block;
  }

  .empty:not(:focus-within, :has(:invalid)) input::-webkit-datetime-edit {
    opacity: 0;
  }

  .error {
    grid-column: 2;
    margin-top: 4px;
    color: var(--danger);
    font-size: 12px;
    line-height: 16px;
  }

  /* Stays in reach when subtasks make the form taller than the window. */
  footer {
    position: sticky;
    bottom: 0;
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin: 4px -20px -16px;
    padding: 12px 20px 16px;
    background: var(--sheet);
  }

  /* Only where the row has no room for its buttons. */
  .open {
    display: none;
    margin-right: auto;
  }

  @media (max-width: 559px) {
    dialog {
      width: calc(100vw - 16px);
      max-height: calc(100vh - 16px - env(safe-area-inset-top) - env(safe-area-inset-bottom));
      margin-top: calc(8px + env(safe-area-inset-top));
    }

    form {
      --label: 112px;
    }

    .open {
      display: block;
    }

    /* Two fields side by side are too narrow for a date in words. */
    .due {
      grid-template-columns: 1fr auto;
    }

    .due .field:first-child {
      grid-column: 1 / -1;
    }
  }
</style>
