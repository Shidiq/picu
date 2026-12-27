<script lang="ts">
  // Records a new key combination for Quick Add.
  import { shortcut } from './backend.ts'

  let { onsaved, onclose }: { onsaved: (keys: string) => void; onclose: () => void } = $props()

  let dialog: HTMLDialogElement
  let current = $state('')
  let error = $state('')

  $effect(() => dialog.showModal())
  shortcut().then((keys) => (current = keys), (reason) => (error = String(reason)))

  async function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' || event.key === 'Tab') return
    event.preventDefault()
    if (['Control', 'Alt', 'Shift', 'Meta'].includes(event.key)) return
    const held = [event.ctrlKey && 'Control', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Super']
    if (!event.ctrlKey && !event.altKey && !event.metaKey) {
      error = 'Sertakan Control, Option, atau Command.'
      return
    }
    try {
      onsaved(await shortcut([...held.filter(Boolean), event.code].join('+')))
      onclose()
    } catch (reason) {
      error = String(reason)
    }
  }
</script>

<dialog bind:this={dialog} {onclose} {onkeydown} aria-label="Pintasan Quick Add">
  <h2>Pintasan Quick Add</h2>
  <p>Sekarang <strong>{current}</strong>. Tekan kombinasi baru, atau Esc untuk membatalkan.</p>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</dialog>

<style>
  dialog {
    padding: 16px;
  }

  h2 {
    margin: 0 0 8px;
    font-size: 15px;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--muted);
  }

  strong {
    color: var(--text);
  }

  .error {
    margin-top: 8px;
    color: var(--danger);
  }
</style>
