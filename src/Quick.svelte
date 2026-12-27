<script lang="ts">
  // The Quick Add panel. It stays loaded and hidden, so opening it only takes a focus change.
  import Composer from './lib/Composer.svelte'
  import { quick } from './lib/backend.ts'

  let composer: Composer
  let error = $state('')
  let today = $state('')

  const shell = quick((day) => {
    today = day
    error = ''
    composer.focus()
  })

  function fit(node: HTMLElement) {
    const observer = new ResizeObserver(() => shell.resize(node.offsetHeight))
    observer.observe(node)
    return () => observer.disconnect()
  }

  function close() {
    composer.reset()
    shell.hide()
  }
</script>

<main {@attach fit} oninput={() => (error = '')}>
  <Composer
    bind:this={composer}
    view={{ kind: 'inbox' }}
    {today}
    onadded={shell.hide}
    onclose={close}
    onerror={(message) => (error = message)}
  />
  {#if error}<p role="alert">{error}</p>{/if}
</main>

<style>
  main {
    padding: 7px 7px 11px;
    /* The panel often opens over a window of the same color. Matches its corner radius. */
    border: 1px solid var(--line);
    border-radius: 14px;
  }

  p {
    margin: 4px 9px 0;
    color: var(--danger);
    font-size: 12px;
  }
</style>
