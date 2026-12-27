<script lang="ts">
  import type { Project } from './backend.ts'
  import Icon from './Icon.svelte'

  let { areas, onopen }: { areas: Project[]; onopen: (id: string) => void } = $props()
</script>

<ul>
  {#each areas as area (area.id)}
    <li>
      <button onclick={() => onopen(area.id)}>
        <span class="tile hue{area.hue}"><Icon name="area" size={18} /></span>
        <strong>{area.name}</strong>
        <span class="count">{area.count ? `${area.count} tugas aktif` : 'Tidak ada tugas aktif'}</span>
      </button>
    </li>
  {/each}
</ul>

<style>
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 12px;
    margin: 8px 10px 0;
    padding: 0;
    list-style: none;
  }

  button {
    display: flex;
    flex-direction: column;
    align-items: start;
    width: 100%;
    height: 100%;
    padding: 14px;
    border: 1px solid var(--edge-line);
    border-radius: 12px;
  }

  button:hover {
    background: var(--hover);
  }

  button:active {
    background: var(--press);
  }

  .tile {
    width: 34px;
    height: 34px;
    margin-bottom: 12px;
    border-radius: 9px;
  }

  strong {
    font-size: 15px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .count {
    margin-top: 2px;
    color: var(--muted-tint);
    font-size: 13px;
  }
</style>
