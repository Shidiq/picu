<script module lang="ts">
  export interface Option {
    label: string
    hint?: string
    run: () => void
  }
</script>

<script lang="ts">
  // A filterable list driven entirely from the keyboard. Used for dates, projects and commands.
  let {
    title,
    placeholder,
    options,
    typed,
    onclose,
  }: {
    title: string
    placeholder: string
    options: Option[]
    /** Turns free text into an extra option, for example a typed date. */
    typed?: (query: string) => Promise<Option | null>
    onclose: () => void
  } = $props()

  let query = $state('')
  let index = $state(0)
  let extra = $state.raw<{ of: string; option: Option | null }>({ of: '', option: null })
  /** Enter came before the typed text was read. */
  let entered = false
  let dialog: HTMLDialogElement

  const shown = $derived.by(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean)
    const hits = options.filter((o) => words.every((w) => o.label.toLowerCase().includes(w)))
    return extra.option && extra.of === query ? [extra.option, ...hits] : hits
  })
  const active = $derived(Math.min(index, shown.length - 1))

  $effect(() => dialog.showModal())
  $effect(() => {
    const of = query
    typed?.(of).catch(() => null).then((option) => {
      if (of !== query) return
      extra = { of, option }
      if (entered) pick(shown[active])
      entered = false
    })
  })
  $effect(() => {
    document.getElementById(`option-${active}`)?.scrollIntoView({ block: 'nearest' })
  })

  function pick(option: Option | undefined) {
    if (!option) return
    // Close first: the action may open the next dialog. Calling the parent instead of
    // `dialog.close()` keeps it synchronous, so a key pressed right after Enter is not lost.
    onclose()
    option.run()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') index = Math.min(active + 1, shown.length - 1)
    else if (event.key === 'ArrowUp') index = Math.max(active - 1, 0)
    else if (event.key === 'Enter' && !event.isComposing) {
      if (typed && extra.of !== query) entered = true
      else pick(shown[active])
    } else return
    event.preventDefault()
  }
</script>

<dialog bind:this={dialog} {onclose} aria-label={title}>
  <input
    type="text"
    role="combobox"
    aria-label={title}
    aria-expanded="true"
    aria-controls="options"
    aria-activedescendant={shown.length ? `option-${active}` : undefined}
    autocomplete="off"
    spellcheck="false"
    {placeholder}
    bind:value={query}
    oninput={() => (index = 0)}
    {onkeydown}
  />
  <ul id="options" role="listbox" aria-label={title}>
    {#each shown as option, i (option)}
      <!-- Keyboard users pick with Enter in the input above. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li id="option-{i}" role="option" aria-selected={i === active} onclick={() => pick(option)}>
        <span>{option.label}</span>
        {#if option.hint}<kbd>{option.hint}</kbd>{/if}
      </li>
    {:else}
      <li class="none">Tidak ada yang cocok dengan “{query}”</li>
    {/each}
  </ul>
</dialog>

<style>
  input {
    padding: 12px 16px;
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: 0;
    background: none;
    font-size: 16px;
    line-height: 24px;
    outline: none;
  }

  ul {
    margin: 0;
    padding: 8px;
    max-height: 340px;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    padding: 6px 8px;
    border-radius: 8px;
  }

  li[role='option']:hover {
    background: var(--hover);
  }

  li[aria-selected='true'],
  li[aria-selected='true']:hover {
    background: var(--select);
  }

  .none {
    color: var(--muted);
  }
</style>
