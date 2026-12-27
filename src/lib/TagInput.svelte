<script lang="ts">
  // Chosen tags sit in the field; the ones left are listed below and filtered while typing.
  // Only existing options: Notion would add a new name to the schema.
  let { options, chosen = $bindable() }: { options: string[]; chosen: string[] } = $props()

  let query = $state('')
  /** The option Enter picks, -1 for none. */
  let index = $state(-1)
  let field: HTMLInputElement

  const wanted = $derived(query.trim().replace(/^@/, '').toLowerCase())
  const shown = $derived(options.filter((o) => !chosen.includes(o) && o.toLowerCase().includes(wanted)))
  const active = $derived(Math.min(index, shown.length - 1))

  // Saving must not silently drop a tag that was typed but not picked.
  $effect(() => field.setCustomValidity(query.trim() ? 'Pilih tag dari daftar, atau hapus teksnya.' : ''))

  function pick(tag: string) {
    chosen = [...chosen, tag]
    query = ''
    index = -1
    field.focus()
  }

  function remove(tag: string) {
    chosen = chosen.filter((t) => t !== tag)
    field.focus()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.isComposing || event.metaKey) return
    const tag = shown[active]
    if (event.key === 'ArrowDown') index = Math.min(active + 1, shown.length - 1)
    else if (event.key === 'ArrowUp') index = Math.max(active - 1, 0)
    else if (event.key === 'Enter' && (tag || query.trim())) tag && pick(tag)
    else if (event.key === 'Tab' && !event.shiftKey && query.trim() && tag) pick(tag)
    else if (event.key === 'Backspace' && !query && chosen.length) remove(chosen.at(-1)!)
    else return
    event.preventDefault()
  }
</script>

<div class="field">
  {#each chosen as tag (tag)}
    <span class="chip">
      {tag}<button type="button" aria-label="Hapus tag {tag}" onclick={() => remove(tag)}>×</button>
    </span>
  {/each}
  <input
    type="text"
    role="combobox"
    aria-label="Tambah tag"
    aria-expanded="true"
    aria-controls="tag-options"
    aria-activedescendant={active >= 0 ? `tag-${active}` : undefined}
    placeholder="Ketik nama tag"
    autocomplete="off"
    autocapitalize="off"
    spellcheck="false"
    bind:this={field}
    bind:value={query}
    oninput={() => (index = query.trim() ? 0 : -1)}
    {onkeydown}
  />
</div>
<ul id="tag-options" role="listbox" aria-label="Tag yang tersedia">
  {#each shown as tag, i (tag)}
    <!-- Keyboard users pick with Enter in the field above. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <li id="tag-{i}" role="option" aria-selected={i === active} onclick={() => pick(tag)}>{tag}</li>
  {/each}
</ul>
{#if !options.length}
  <p>Belum ada tag di Notion</p>
{:else if wanted && !shown.length}
  <p role="status">Tidak ada tag lain yang cocok dengan “{query.trim()}”. Tag baru dibuat di Notion.</p>
{/if}

<style>
  .field,
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .field {
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 8px;
  }

  .field:hover,
  .field:focus-within {
    background: var(--fill);
  }

  .field:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  input {
    flex: 1;
    width: auto;
    min-width: 110px;
    min-height: 0;
    padding: 1px 4px;
    background: none;
    border: 0;
    outline: none;
  }

  .chip,
  li {
    padding: 2px 8px;
    border-radius: 6px;
  }

  .chip {
    display: flex;
    padding-right: 0;
    background: var(--token);
  }

  .chip button {
    padding: 0 8px;
    border-radius: 6px;
  }

  ul {
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    border: 1px solid var(--line);
  }

  li:hover {
    background: var(--hover);
  }

  li[aria-selected='true'] {
    background: var(--select);
    border-color: var(--accent);
  }

  p {
    margin: 8px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
</style>
