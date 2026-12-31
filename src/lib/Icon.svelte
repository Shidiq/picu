<script module lang="ts">
  // Drawn for Picu on a 16 px grid: 1.4 px lines with round ends, like the task checkbox. Always the color of the text.
  const PATHS = {
    inbox: 'M2.5 9.3l1.7-5a1.6 1.6 0 0 1 1.5-1.1h4.6a1.6 1.6 0 0 1 1.5 1.1l1.7 5v2.4a1.7 1.7 0 0 1-1.7 1.7H4.2a1.7 1.7 0 0 1-1.7-1.7zM2.5 9.3h3l1 1.7h3l1-1.7h3',
    // A sun: the day at hand.
    today: 'M4.8 8a3.2 3.2 0 1 0 6.4 0 3.2 3.2 0 1 0-6.4 0M8 1.6v1M8 13.4v1M1.6 8h1M13.4 8h1M3.5 3.5l.7.7M11.8 11.8l.7.7M12.5 3.5l-.7.7M4.2 11.8l-.7.7',
    upcoming: 'M4.5 3.2h7a2 2 0 0 1 2 2v6.3a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V5.2a2 2 0 0 1 2-2zM2.5 6.7h11M5.4 1.9v2.3M10.6 1.9v2.3M5.6 10.1h4.6M8.7 8.6l1.5 1.5-1.5 1.5',
    waiting: 'M4.3 2.4h7.4M4.3 13.6h7.4M5.2 2.4v1.7C5.2 6 8 6.6 8 8s-2.8 2-2.8 3.9v1.7M10.8 2.4v1.7C10.8 6 8 6.6 8 8s2.8 2 2.8 3.9v1.7',
    all: 'M6.4 4h7M6.4 8h7M6.4 12h7M2.8 4h.4M2.8 8h.4M2.8 12h.4',
    // The app's mark: the check leaves the ring.
    completed: 'M12.75 7.7a5.2 5.2 0 1 1-3.4-4.2M5.3 8.4l2 2 5.4-6.5',
    area: 'M8 2.6l5.6 3.1L8 8.8 2.4 5.7zM2.4 9.6L8 12.7l5.6-3.1',
    project: 'M2.4 11.6V4.7a1.5 1.5 0 0 1 1.5-1.5h2.3l1.6 1.9h4.3a1.5 1.5 0 0 1 1.5 1.5v5a1.5 1.5 0 0 1-1.5 1.5H3.9a1.5 1.5 0 0 1-1.5-1.5z',
    calendar: 'M4.5 3.2h7a2 2 0 0 1 2 2v6.3a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2V5.2a2 2 0 0 1 2-2zM2.5 6.7h11M5.4 1.9v2.3M10.6 1.9v2.3',
    // Columns of cards.
    board: 'M2.4 3.2h2.8v9.6H2.4zM6.6 3.2h2.8v5.6H6.6zM10.8 3.2h2.8v7.6h-2.8z',
    // A mortarboard.
    lectures: 'M8 3.2l6.2 2.9L8 9 1.8 6.1zM4.5 7.5v3.2c.9.9 2.1 1.4 3.5 1.4s2.6-.5 3.5-1.4V7.5M14.2 6.1v3.6',
    tag: 'M8.6 2.8h3.9a.7.7 0 0 1 .7.7v3.9L7.9 12.7a1.3 1.3 0 0 1-1.8 0L3.3 9.9a1.3 1.3 0 0 1 0-1.8zM10.6 5.4h.01',
    // A parent with its steps below.
    steps: 'M3 3.6h10M4.6 3.6v7.2a1.4 1.4 0 0 0 1.4 1.4h1.2M4.6 7.8h2.6M9.6 7.8H13M9.6 12.2H13',
    status: 'M13.4 8A5.4 5.4 0 1 1 2.6 8a5.4 5.4 0 0 1 10.8 0zM8 5v3.2l2 1.2',
    search: 'M11.3 7a4.3 4.3 0 1 1-8.6 0 4.3 4.3 0 0 1 8.6 0zM10.2 10.2l3.2 3.2',
    add: 'M8 3.4v9.2M3.4 8h9.2',
    refresh: 'M12.9 8a4.9 4.9 0 1 1-1.5-3.5L13 6M13 3.1V6h-2.9',
    repeat: 'M3 7.3a5 5 0 0 1 8.7-2.7L13 6M13 3.1V6h-2.9M13 8.7a5 5 0 0 1-8.7 2.7L3 10M3 12.9V10h2.9',
    flag: 'M4.2 13.8V2.6M4.2 3.3c2.6-1.4 4.8 1.2 7.8 0v5.6c-3 1.2-5.2-1.4-7.8 0',
    edit: 'M10.6 3.1l2.3 2.3-7.3 7.3-2.9.6.6-2.9z',
    external: 'M9.2 3H13v3.8M13 3L7.6 8.4M11.4 9.4v2.3a1.3 1.3 0 0 1-1.3 1.3H4.3A1.3 1.3 0 0 1 3 11.7V5.9a1.3 1.3 0 0 1 1.3-1.3h2.3',
    sort: 'M4.6 3.4v9.2M2.6 10.6l2 2 2-2M9 4.2h4.6M9 8h3.2M9 11.8h1.8',
    menu: 'M2.6 4.4h10.8M2.6 8h10.8M2.6 11.6h10.8',
    settings: 'M2.4 5h5.4M12.2 5h1.4M10 2.9a2.1 2.1 0 1 0 0 4.2 2.1 2.1 0 1 0 0-4.2M2.4 11h1.4M8.2 11h5.4M6 8.9a2.1 2.1 0 1 0 0 4.2 2.1 2.1 0 1 0 0-4.2',
    help: 'M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM6.3 6.5a1.75 1.75 0 1 1 2.6 1.5c-.6.3-.9.7-.9 1.2M8 11.3h.01',
    down: 'M4.8 6.4L8 9.6l3.2-3.2',
    previous: 'M9.6 4.8L6.4 8l3.2 3.2',
    next: 'M6.4 4.8L9.6 8l-3.2 3.2',
  }
  export type IconName = keyof typeof PATHS
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props()
</script>

<!-- Decoration only: the text next to it carries the meaning. -->
<svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true">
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
</style>
