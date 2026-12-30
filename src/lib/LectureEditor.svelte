<script lang="ts">
  // What can be changed about a lecture. The rest belongs to Notion.
  import { lectureHours, lectureName, lecturePlace, openInNotion, type Command, type Lecture } from './backend.ts'
  import { longLabel } from './dates.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    lecture,
    statuses,
    modes,
    onsave,
    onclose,
  }: {
    lecture: Lecture
    statuses: string[]
    modes: string[]
    onsave: (command: Command) => void
    onclose: () => void
  } = $props()

  // The form keeps its own copy; the page may refresh underneath it.
  // svelte-ignore state_referenced_locally
  const original = $state.snapshot(lecture)
  let topic = $state(original.topic)
  let note = $state(original.note)
  let status = $state(original.status)
  let mode = $state(original.mode ?? '')
  let dialog: HTMLDialogElement

  const days = [original.date, original.until].filter((d) => d !== null).map(longLabel).join(' sampai ')
  const about = [original.title && lecturePlace(original), days || 'Tanpa tanggal', lectureHours(original)].filter(Boolean).join(', ')

  // Options that are not in the schema stay selectable instead of vanishing.
  const withCurrent = (options: string[], current: string) =>
    !current || options.includes(current) ? options : [...options, current]

  $effect(() => dialog.showModal())

  function save(event?: Event) {
    event?.preventDefault()
    // Only what was changed: writing a text again would strip its formatting in Notion.
    const change = {
      topic: topic === original.topic ? undefined : topic,
      note: note === original.note ? undefined : note,
      status: status === original.status ? undefined : status,
      mode: mode === (original.mode ?? '') ? undefined : mode,
    }
    if (Object.values(change).some((value) => value !== undefined)) {
      onsave({ cmd: 'edit_lecture', id: original.id, ...change })
    }
    onclose()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && event.metaKey) save(event)
  }
</script>

{#snippet name(icon: IconName, text: string)}
  <span class="name"><Icon name={icon} />{text}</span>
{/snippet}

<dialog bind:this={dialog} tabindex="-1" {onclose} {onkeydown} aria-label="Edit pertemuan">
  <form onsubmit={save}>
    <h2>{lectureName(original)}</h2>
    <p>
      {about}
      {#if original.material}
        <button type="button" onclick={() => openInNotion(original.material!)}>Buka materi<Icon name="external" size={14} /></button>
      {/if}
    </p>
    <label class="row">
      {@render name('project', 'Topik')}
      <input type="text" bind:value={topic} autocomplete="off" />
    </label>
    <label class="row top">
      {@render name('edit', 'Catatan')}
      <textarea rows="4" bind:value={note}></textarea>
    </label>
    <label class="row">
      {@render name('status', 'Status')}
      <select bind:value={status}>
        {#each withCurrent(statuses, original.status) as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <label class="row">
      {@render name('board', 'Mode')}
      <select bind:value={mode}>
        <option value="">Tanpa mode</option>
        {#each withCurrent(modes, original.mode ?? '') as option (option)}<option>{option}</option>{/each}
      </select>
    </label>
    <footer>
      <button type="button" class="button" onclick={onclose}>Batal</button>
      <button type="submit" class="button primary">Simpan</button>
    </footer>
  </form>
</dialog>

<style>
  form {
    display: grid;
    gap: 6px;
    padding: 18px 20px 16px;
  }

  h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    line-height: 24px;
    overflow-wrap: anywhere;
  }

  p {
    display: flex;
    justify-content: space-between;
    margin: 0 0 8px;
    color: var(--muted);
  }

  p button {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 6px;
    color: var(--text);
    border-radius: 7px;
  }

  p button:hover {
    background: var(--press);
  }

  .row {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    align-items: center;
  }

  .top {
    align-items: start;
  }

  .name {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--muted-tint);
    line-height: 32px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 10px;
  }
</style>
