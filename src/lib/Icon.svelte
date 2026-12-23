<script module lang="ts">
  // Drawn for Picu on a 16 px grid: 1.4 px lines with round ends, like the task checkbox.
  const CALENDAR = 'M4.5 3.2h7a2 2 0 0 1 2 2v6.3a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V5.2a2 2 0 0 1 2-2zM2.5 6.7h11M5.4 1.9v2.3M10.6 1.9v2.3'
  const CLOUD = 'M4.9 12.6a2.9 2.9 0 0 1-.4-5.8 3.8 3.8 0 0 1 7.3.7 2.6 2.6 0 0 1-.3 5.1z'
  const PATHS = {
    inbox: 'M2.5 9.3l1.7-5a1.6 1.6 0 0 1 1.5-1.1h4.6a1.6 1.6 0 0 1 1.5 1.1l1.7 5v2.4a1.7 1.7 0 0 1-1.7 1.7H4.2a1.7 1.7 0 0 1-1.7-1.7zM2.5 9.3h3l1 1.7h3l1-1.7h3',
    // A sun: the day at hand.
    today: 'M4.8 8a3.2 3.2 0 1 0 6.4 0 3.2 3.2 0 1 0-6.4 0M8 1.6v1M8 13.4v1M1.6 8h1M13.4 8h1M3.5 3.5l.7.7M11.8 11.8l.7.7M12.5 3.5l-.7.7M4.2 11.8l-.7.7',
    upcoming: `${CALENDAR}M5.6 10.1h4.6M8.7 8.6l1.5 1.5-1.5 1.5`,
    waiting: 'M4.3 2.4h7.4M4.3 13.6h7.4M5.2 2.4v1.7C5.2 6 8 6.6 8 8s-2.8 2-2.8 3.9v1.7M10.8 2.4v1.7C10.8 6 8 6.6 8 8s2.8 2 2.8 3.9v1.7',
    all: 'M6.6 4h6.8M6.6 8h6.8M6.6 12h6.8',
    // The app's mark: the check leaves the ring.
    completed: 'M12.75 7.7a5.2 5.2 0 1 1-3.4-4.2M5.3 8.4l2 2 5.4-6.5',
    area: 'M8 2.6l5.6 3.1L8 8.8 2.4 5.7zM2.4 9.6L8 12.7l5.6-3.1',
    project: 'M2.4 11.6V4.7a1.5 1.5 0 0 1 1.5-1.5h2.3l1.6 1.9h4.3a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1-1.5 1.5H3.9a1.5 1.5 0 0 1-1.5-1.5z',
    search: 'M11.3 7a4.3 4.3 0 1 1-8.6 0 4.3 4.3 0 0 1 8.6 0zM10.2 10.2l3.2 3.2',
    add: 'M8 3.4v9.2M3.4 8h9.2',
    repeat: 'M3 7.3a5 5 0 0 1 8.7-2.7L13 6M13 3.1V6h-2.9M13 8.7a5 5 0 0 1-8.7 2.7L3 10M3 12.9V10h2.9',
    synced: CLOUD,
    offline: `${CLOUD}M2.6 2.6l10.8 10.8`,
    failed: 'M8 2.7l5.7 10.2H2.3zM8 6.6v2.8M8 11.1h.01',
  }
  /** The six lists have a color and a solid part. Everything else is a line in the color of its text. */
  const SOLID: Partial<Record<keyof typeof PATHS, string>> = {
    inbox: 'M2.5 9.3h3l1 1.7h3l1-1.7h3v2.4a1.7 1.7 0 0 1-1.7 1.7H4.2a1.7 1.7 0 0 1-1.7-1.7z',
    today: 'M4.8 8a3.2 3.2 0 1 0 6.4 0 3.2 3.2 0 1 0-6.4 0',
    upcoming: 'M2.5 6.7V5.2a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v1.5z',
    waiting: 'M5.2 13.6v-1.7C5.2 10.3 6.6 9.8 8 9.4c1.4.4 2.8.9 2.8 2.5v1.7z',
    all: [4, 8, 12].map((y) => `M2.2 ${y}a1.2 1.2 0 1 0 2.4 0 1.2 1.2 0 1 0-2.4 0`).join(''),
    completed: '',
  }
  export type IconName = keyof typeof PATHS
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props()
</script>

<!-- Decoration only: the text next to it carries the meaning. -->
<svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true" style:color={name in SOLID ? `var(--${name})` : null}>
  {#if SOLID[name]}<path class="solid" d={SOLID[name]} />{/if}
  <path d={PATHS[name]} />
</svg>

<style>
  svg {
    display: block;
    flex: none;
  }

  path {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .solid {
    fill: currentColor;
    stroke: none;
  }
</style>
