<script lang="ts">
  // First start on iPad, iPhone and Android. On the Mac the token comes from the Mac's own Keychain.
  import { invoke } from '@tauri-apps/api/core'

  let token = $state('')
  let error = $state('')

  async function save(event: SubmitEvent) {
    event.preventDefault()
    try {
      await invoke('save_token', { token })
      token = ''
      location.replace('/')
    } catch (e) {
      error = String(e)
    }
  }
</script>

<form onsubmit={save}>
  <h1>Hubungkan ke Notion</h1>
  <label for="secret">Token Notion</label>
  <!-- Not "token": the address ends in #token, and the page would scroll to it. -->
  <input id="secret" type="password" autocomplete="off" bind:value={token} aria-describedby="hint" />
  <p id="hint">Disimpan terenkripsi di perangkat ini.</p>
  {#if error}<p role="alert">{error}</p>{/if}
  <button class="button primary">Simpan</button>
</form>

<style>
  form {
    display: grid;
    gap: 12px;
    max-width: 420px;
    margin: 0 auto;
    padding: 20vh 20px 0;
  }
  input {
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    font-size: 16px;
  }
  .button {
    justify-self: start;
  }
</style>
