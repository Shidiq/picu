<script module lang="ts">
  export interface Group {
    label?: string
    options: { value: string; name: string }[]
  }
</script>

<script lang="ts">
  // A compact button over a native select, so that it opens the menu of macOS itself.
  import Icon, { type IconName } from './Icon.svelte'

  let {
    name,
    icon,
    value,
    fallback = '',
    groups,
    onpick,
  }: {
    name: string
    icon?: IconName
    value: string
    /** The value that changes nothing. The button then shows its own name. */
    fallback?: string
    groups: Group[]
    onpick: (value: string) => void
  } = $props()

  const chosen = $derived(groups.flatMap((g) => g.options).find((o) => o.value === value)?.name)
</script>

{#snippet options(group: Group)}
  {#each group.options as option (option.value)}<option value={option.value}>{option.name}</option>{/each}
{/snippet}

<span class={['menu', { set: value !== fallback }]}>
  {#if icon}<Icon name={icon} />{/if}
  <span class="text" aria-hidden="true">{value === fallback ? name : (chosen ?? name)}</span>
  <Icon name="down" size={12} />
  <select aria-label={name} title={name} {value} onchange={(event) => onpick(event.currentTarget.value)}>
    {#each groups as group (group.label)}
      {#if group.label}<optgroup label={group.label}>{@render options(group)}</optgroup>{:else}{@render options(group)}{/if}
    {/each}
  </select>
</span>

<style>
  .menu {
    position: relative;
    display: flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 8px 0 10px;
    color: var(--muted-tint);
    font-size: 13px;
    border-radius: 7px;
  }

  .text {
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu:hover {
    color: var(--text);
    background: var(--hover);
  }

  .set,
  .set:hover {
    color: var(--text);
    background: var(--press);
    font-weight: 500;
  }

  .menu:has(:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  select {
    position: absolute;
    inset: 0;
    height: 100%;
    min-height: 0;
    padding: 0;
    opacity: 0;
  }

  option,
  optgroup {
    color: var(--text);
    background: var(--sheet);
  }
</style>
