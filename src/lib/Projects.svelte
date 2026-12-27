<script lang="ts">
  // Every open project with how far it is, by the category it has in Notion.
  import type { Project } from './backend.ts'
  import { label } from './dates.ts'
  import Icon from './Icon.svelte'
  import { categoryName } from './list.ts'

  let { projects, today, onopen }: { projects: Project[]; today: string; onopen: (id: string) => void } = $props()

  const NONE = 'Tanpa kategori'
  const groups = $derived(
    [...Map.groupBy(projects, (p) => p.category ?? '')]
      // By the number in front of the name, projects without a category last.
      .sort(([a], [b]) => Number(!a) - Number(!b) || a.localeCompare(b))
      .map(([category, projects]) => ({ name: category ? categoryName(category) : NONE, projects })),
  )
</script>

<div class="head" aria-hidden="true">
  <span>Nama</span><span class="progress">Progres</span><span>Deadline</span>
</div>
{#each groups as group (group.name)}
  <h2>{group.name}<span>{group.projects.length}</span></h2>
  <ul aria-label={group.name}>
    {#each group.projects as project (project.id)}
      <li>
        <button onclick={() => onopen(project.id)}>
          <span class="name"><span class="tile"><Icon name="project" size={14} /></span><span>{project.name}</span></span>
          <span class="progress">
            {#if project.count + project.done}
              <span class="bar" aria-hidden="true"><span style:width="{(100 * project.done) / (project.count + project.done)}%"></span></span>
              <span>{project.done} dari {project.count + project.done}<span class="spoken"> tugas selesai</span></span>
            {:else}
              Belum ada tugas
            {/if}
          </span>
          <span class={{ late: project.due && project.due < today }}>{project.due ? label(project.due, today) : ''}</span>
        </button>
      </li>
    {/each}
  </ul>
{/each}

<style>
  .head,
  button {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 190px 96px;
    gap: 16px;
    align-items: center;
    width: 100%;
    padding: 6px 10px;
  }

  .head {
    margin-bottom: 4px;
    color: var(--muted);
    font-size: 12px;
  }

  h2 {
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 6px 10px;
    font-size: 14px;
    font-weight: 600;
    background: var(--side);
    border-radius: 8px;
  }

  h2 span {
    color: var(--muted);
    font-weight: 400;
  }

  ul {
    margin: 2px 0 18px;
    padding: 0;
    list-style: none;
  }

  button {
    min-height: 40px;
    color: var(--muted-tint);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    border-radius: 9px;
  }

  button:hover {
    background: var(--hover);
  }

  button:active {
    background: var(--press);
  }

  .name {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    color: var(--text);
    font-size: 14px;
    overflow-wrap: anywhere;
  }

  .tile {
    width: 24px;
    height: 24px;
    border-radius: 7px;
  }

  .progress {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .bar {
    flex: none;
    width: 96px;
    height: 6px;
    overflow: hidden;
    background: var(--line);
    border-radius: 3px;
  }

  .bar span {
    display: block;
    height: 100%;
    background: var(--muted);
    border-radius: 3px;
  }

  .spoken {
    position: absolute;
    clip-path: inset(50%);
  }

  .late {
    color: var(--danger);
  }

  @container (max-width: 620px) {
    .head,
    button {
      grid-template-columns: minmax(0, 1fr) 62px 80px;
      gap: 10px;
    }

    .bar {
      display: none;
    }
  }
</style>
