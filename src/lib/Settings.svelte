<script lang="ts">
  // Everything that can be set, in one place. The same switches are in the command list.
  import { native, shortcut, type Status } from './backend.ts'
  import Shortcut from './Shortcut.svelte'

  let {
    atLogin,
    mirror,
    agenda,
    kuliah,
    kuliahError,
    onlogin,
    ontodoist,
    oncalendar,
    onkuliah,
    onclose,
  }: {
    atLogin: boolean
    /** Null while the Todoist mirror is off. */
    mirror: Status | null
    /** Null while tasks are not sent to Calendar. */
    agenda: Status | null
    /** Null while the lectures are off. */
    kuliah: Status | null
    /** Why they could not be switched on. */
    kuliahError: string
    onlogin: () => void
    ontodoist: () => void
    oncalendar: () => void
    onkuliah: () => void
    onclose: () => void
  } = $props()

  let dialog: HTMLDialogElement
  let keys = $state('')
  let recording = $state(false)

  $effect(() => dialog.showModal())
  shortcut().then((now) => (keys = now), () => (keys = 'tidak aktif'))

  const reason = (status: Status | null) => (status?.state === 'failed' ? status.reason : '')
</script>

{#snippet toggle(id: string, name: string, text: string, on: boolean, change: () => void, error = '')}
  <label class="row">
    <span>
      <span id="{id}-name">{name}</span>
      <span id="{id}-text" class={['text', { error }]}>{error || text}</span>
    </span>
    <!-- The switch only moves once the change is made, so that a failed one leaves it where it was. -->
    <input
      type="checkbox"
      {...{ switch: true }}
      checked={on}
      aria-labelledby="{id}-name"
      aria-describedby="{id}-text"
      onclick={(event) => {
        event.preventDefault()
        change()
      }}
    />
  </label>
{/snippet}

<dialog bind:this={dialog} {onclose} aria-label="Pengaturan">
  <div class="body">
    <h2>Umum</h2>
    {@render toggle('login', 'Buka Picu saat login', 'Hanya di menu bar, tanpa jendela.', atLogin, onlogin)}
    <div class="row">
      <span>
        Pintasan Quick Add
        <span class="text">Sekarang <kbd>{keys}</kbd>, berlaku di atas aplikasi apa pun.</span>
      </span>
      <button class="button" onclick={() => (recording = true)}>Ubah</button>
    </div>

    {#if native}
      <h2>Halaman</h2>
      {@render toggle(
        'lectures',
        'Kuliah',
        'Pertemuan dan catatannya, dari Lecture Logs dan Course Offerings di Notion.',
        !!kuliah,
        onkuliah,
        kuliahError || reason(kuliah),
      )}
      <h2>Kirim tugas ke aplikasi lain</h2>
      {@render toggle(
        'calendar',
        'Google Calendar',
        'Semua tugas bertanggal, lewat Calendar di Mac ini. Perubahan di sana tidak kembali ke Picu.',
        !!agenda,
        oncalendar,
        reason(agenda),
      )}
      {@render toggle(
        'todoist',
        'Todoist',
        'Tugas Hari ini. Centang di Todoist menyelesaikan tugas di Picu.',
        !!mirror,
        ontodoist,
        reason(mirror),
      )}
    {/if}
  </div>
  <footer>
    <button class="button primary" onclick={onclose}>Tutup</button>
  </footer>
</dialog>

{#if recording}
  <Shortcut onsaved={(now) => (keys = now)} onclose={() => (recording = false)} />
{/if}

<style>
  .body {
    padding: 16px 16px 0;
    max-height: calc(100vh - 220px);
    overflow-y: auto;
  }

  h2 {
    margin: 16px 0 4px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }

  h2:first-child {
    margin-top: 0;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 8px 0;
  }

  .text {
    display: block;
    color: var(--muted);
  }

  .error {
    color: var(--danger);
  }

  kbd {
    color: var(--text);
  }

  /* The general input style is for text fields. */
  input {
    flex: none;
    width: auto;
    min-height: 0;
    margin: 0;
    padding: 0;
    accent-color: var(--accent);
    cursor: default;
  }

  .button {
    flex: none;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    padding: 16px;
  }
</style>
