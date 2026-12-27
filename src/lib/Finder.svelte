<script lang="ts">
  // A field that holds one project or task, found by typing part of its name. Empty means none.
  import type { Choice } from './backend.ts'
  import Icon, { type IconName } from './Icon.svelte'

  let {
    label,
    icon,
    placeholder,
    value = $bindable(),
    find,
    onpick,
  }: {
    label: string
    icon: IconName
    placeholder: string
    value: Choice | null
    find: (query: string) => Promise<Choice[]>
    onpick?: (choice: Choice) => void
  } = $props()

  const id = $props.id()
  // svelte-ignore state_referenced_locally
  let text = $state(value?.name ?? '')
  let open = $state(false)
  /** The choice Enter picks, -1 for none. */
  let index = $state(-1)
  let found = $state.raw<Choice[]>([])
  /** The query `found` answers. */
  let answered = $state<string | null>(null)
  /** Enter came before the answer. */
  let entered = false
  let field: HTMLInputElement

  const active = $derived(Math.min(index, found.length - 1))

  // The form can change the value too.
  $effect(() => {
    text = value?.name ?? ''
  })
  // Saving must not silently drop a name that was typed but not picked.
  $effect(() => {
    field.setCustomValidity(text.trim() && text !== value?.name ? 'Pilih dari daftar, atau kosongkan.' : '')
  })
  $effect(() => {
    if (open && active >= 0) document.getElementById(`${id}-${active}`)?.scrollIntoView({ block: 'nearest' })
  })

  async function search(query: string) {
    open = true
    // Enter in an emptied field leaves it empty.
    index = query.trim() ? 0 : -1
    const answer = await find(query).catch(() => [])
    // The first answer comes while the field still shows the current name.
    if (query !== (text === value?.name ? '' : text)) return
    found = answer
    answered = query
    if (entered && found[0]) pick(found[0])
    entered = false
  }

  function oninput() {
    entered = false
    if (!text.trim()) value = null
    search(text)
  }

  function pick(choice: Choice) {
    value = choice
    text = choice.name
    open = false
    onpick?.(choice)
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.isComposing || event.metaKey) return
    const typed = !!text.trim() && text !== value?.name
    if (event.key === 'ArrowDown') open ? (index = Math.min(active + 1, found.length - 1)) : search('')
    else if (event.key === 'ArrowUp' && open) index = Math.max(active - 1, 0)
    else if (event.key === 'Escape' && open) open = false
    else if ((event.key === 'Enter' && open) || (event.key === 'Tab' && !event.shiftKey && typed)) {
      if (typed && answered !== text) entered = true
      else if (found[active]) pick(found[active])
      else open = false
      // Tab moves on after picking.
      if (event.key === 'Tab') return
    } else return
    event.preventDefault()
  }
</script>

<div>
  <label for={id}><Icon name={icon} />{label}</label>
  <div class="field">
    <input
      {id}
      type="text"
      role="combobox"
      aria-expanded={open}
      aria-controls="{id}-list"
      aria-activedescendant={open && active >= 0 ? `${id}-${active}` : undefined}
      autocomplete="off"
      spellcheck="false"
      {placeholder}
      bind:this={field}
      bind:value={text}
      onfocus={() => field.select()}
      onclick={() => open || search('')}
      onblur={() => (open = false)}
      {oninput}
      {onkeydown}
    />
    {#if open}
      <ul id="{id}-list" role="listbox" aria-label={label}>
        {#each found as choice, i (choice.id)}
          <!-- Keyboard users pick with Enter in the field above, which keeps the focus. -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <li
            id="{id}-{i}"
            role="option"
            aria-selected={i === active}
            onmousedown={(event) => event.preventDefault()}
            onclick={() => pick(choice)}
          >
            <span>{choice.name}</span><small>{choice.hint}</small>
          </li>
        {:else}
          {#if answered !== null}<li class="none">Tidak ada yang cocok</li>{/if}
        {/each}
      </ul>
    {/if}
  </div>
</div>

<style>
  div {
    display: grid;
    grid-template-columns: var(--label) 1fr;
    align-items: center;
  }

  .field {
    display: block;
    position: relative;
    min-width: 0;
  }

  label {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--muted-tint);
  }

  input {
    text-overflow: ellipsis;
  }

  /* Over the fields below, so that nothing moves away under the pointer. */
  ul {
    position: absolute;
    z-index: 2;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    max-height: 220px;
    margin: 0;
    padding: 4px;
    overflow-y: auto;
    list-style: none;
    background: var(--sheet);
    border-radius: 8px;
    box-shadow: var(--shadow);
  }

  li {
    padding: 4px 8px;
    border-radius: 6px;
  }

  span,
  small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  small,
  .none {
    color: var(--muted);
    font-size: 12px;
  }

  li[role='option']:hover {
    background: var(--hover);
  }

  li[aria-selected='true'],
  li[aria-selected='true']:hover {
    background: var(--select);
  }
</style>
