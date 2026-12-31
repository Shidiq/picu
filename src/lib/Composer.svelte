<script lang="ts">
  // One line that becomes a task. The core reads it; recognized phrases are highlighted while typing.
  import { tick } from 'svelte'
  import { call, type Added, type Parsed, type View } from './backend.ts'
  import { label } from './dates.ts'

  let {
    view,
    today,
    onadded,
    onclose,
    onerror,
  }: {
    view: View
    today: string
    /** `assigned` if it came from a lecture. */
    onadded: (added: Added, assigned: boolean) => void
    onclose: () => void
    onerror: (message: string) => void
  } = $props()

  /** An iPad or iPhone, where there may be no Esc. */
  const touch = navigator.maxTouchPoints > 0

  let text = $state('')
  /** The lecture the task comes from. */
  let lecture: string | undefined
  let ignored = $state.raw<string[]>([])
  /** What the core made of `text`. Out of date while `of` differs from it. */
  let parsed = $state.raw<{ of: string; result: Parsed } | null>(null)
  let chosen = $state(-1)
  let field: HTMLTextAreaElement

  const result = $derived(parsed?.of === text ? parsed.result : null)
  const names = $derived(result?.suggestions?.names ?? [])
  const pieces = $derived.by(() => {
    const out: { text: string; token: boolean }[] = []
    let at = 0
    for (const { start, end } of result?.tokens ?? []) {
      out.push({ text: text.slice(at, start), token: false }, { text: text.slice(start, end), token: true })
      at = end
    }
    return [...out, { text: text.slice(at), token: false }]
  })
  const facts = $derived.by(() => {
    if (!result) return []
    const { date, time, project, tags, priority, recurrence, tokens } = result
    const repeats = recurrence && tokens.find((t) => t.kind === 'recurrence')
    return [
      date && [label(date, today), time].filter(Boolean).join(' '),
      repeats && text.slice(repeats.start, repeats.end),
      project,
      priority && `Prioritas ${priority}`,
      ...tags.map((tag) => `@${tag}`),
    ].filter(Boolean)
  })

  $effect(() => field.focus())

  export function focus() {
    field.focus()
    field.setSelectionRange(text.length, text.length)
    // The date may have changed since the text was typed.
    if (text) read()
  }

  /** Starts a task from a lecture. Its name is only text, whatever words are in it. */
  export function begin(start: string, from: string) {
    if (!text.trim() || lecture) {
      text = start
      ignored = [start]
      lecture = from
    }
    tick().then(focus)
  }

  async function read() {
    const of = text
    chosen = -1
    try {
      const result = await call<Parsed>({ cmd: 'parse', text: of, ignored, caret: field.selectionStart })
      if (of === text) parsed = { of, result }
    } catch (error) {
      onerror(String(error))
    }
  }

  /** Left empty, it goes away. Not at once: iOS takes the focus away for a moment while it shows the keyboard. */
  function onblur() {
    if (touch) setTimeout(() => field && document.activeElement !== field && !text.trim() && onclose(), 200)
  }

  function oninput() {
    if (/[\r\n]/.test(text)) text = text.replace(/\s*[\r\n]+\s*/g, ' ')
    // Once the words are gone, typing them again means it.
    ignored = ignored.filter((phrase) => text.includes(phrase))
    read()
  }

  export function reset() {
    // iOS drops the keys that follow a value set by code, but not those that follow an edit.
    // Not on the Mac, where Undo would bring the old text back.
    if (touch) {
      field.select()
      document.execCommand('delete')
    }
    text = ''
    ignored = []
    lecture = undefined
    parsed = null
    chosen = -1
    field.focus()
  }

  /** Empties the field before the task is saved, so that what is typed meanwhile starts the next one. */
  async function save() {
    if (!text.trim()) return
    const sent = { text, ignored, lecture }
    reset()
    try {
      const added = await call<Added>({ cmd: 'add', view, ...sent })
      onadded(added, !!sent.lecture)
    } catch (error) {
      text = text ? `${sent.text} ${text}` : sent.text
      ignored = [...sent.ignored, ...ignored]
      lecture = sent.lecture
      await tick()
      read()
      onerror(String(error))
    }
  }

  async function complete(name: string) {
    const range = result?.suggestions
    if (!range) return
    const rest = text.slice(range.end)
    text = `${text.slice(0, range.start)}${name}${rest.startsWith(' ') ? '' : ' '}${rest}`
    await tick()
    const caret = range.start + name.length + 1
    field.setSelectionRange(caret, caret)
    field.focus()
    read()
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.isComposing) return
    const caret = field.selectionStart
    const plain = !event.metaKey && !event.altKey && !event.ctrlKey
    const token = result?.tokens.find((t) => t.end === caret && field.selectionEnd === caret)
    if (event.key === 'Backspace' && plain && token) {
      ignored = [...ignored, text.slice(token.start, token.end)]
      read()
    } else if (event.key === 'ArrowDown' && names.length) chosen = (chosen + 1) % names.length
    else if (event.key === 'ArrowUp' && names.length) chosen = chosen <= 0 ? names.length - 1 : chosen - 1
    else if (event.key === 'Tab' && names.length) complete(names[Math.max(chosen, 0)]!)
    else if (event.key === 'Enter') chosen >= 0 && names[chosen] ? complete(names[chosen]!) : save()
    else if (event.key === 'Escape') onclose()
    else return
    event.preventDefault()
  }
</script>

<div class="composer">
  <div class="field">
    <div class="mirror" aria-hidden="true">
      {#each pieces as piece}{#if piece.token}<mark>{piece.text}</mark>{:else}{piece.text}{/if}{/each}&nbsp;
    </div>
    <textarea
      rows="1"
      aria-label="Tugas baru"
      aria-describedby="facts"
      placeholder="Kirim nilai besok jam 14 #proyek p1"
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      bind:this={field}
      bind:value={text}
      {oninput}
      {onkeydown}
      {onblur}
    ></textarea>
  </div>
  {#if names.length}
    <ul role="listbox" aria-label="Saran">
      {#each names as name, i (name)}
        <!-- Keyboard users complete with Tab in the field above. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li role="option" aria-selected={i === Math.max(chosen, 0)} onclick={() => complete(name)}>
          <span>{name}</span>
          {#if i === Math.max(chosen, 0)}<kbd>Tab</kbd>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  <p id="facts" role="status">{facts.length ? facts.join('  ·  ') : touch ? 'Enter menyimpan' : 'Enter menyimpan, Esc menutup'}</p>
</div>

<style>
  .field {
    display: grid;
  }

  /* The text area sits exactly over its copy, which carries the highlights and sets the height. */
  .mirror,
  textarea {
    grid-area: 1 / 1;
    padding: 8px;
    border: 1px solid transparent;
    border-radius: 8px;
    font: inherit;
    font-size: 15px;
    line-height: 22px;
    letter-spacing: normal;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .mirror {
    color: transparent;
  }

  @media (max-width: 559px) {
    .mirror,
    textarea {
      font-size: 16px;
    }
  }

  mark {
    color: transparent;
    background: var(--token);
    border-radius: 3px;
  }

  textarea {
    height: 100%;
    background: none;
    /* The card around it shows where the text goes. */
    outline: none;
    overflow: hidden;
    resize: none;
  }

  ul {
    margin: 4px 0 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    padding: 4px 8px;
    border-radius: 8px;
  }

  li:hover {
    background: var(--hover);
  }

  li[aria-selected='true'] {
    background: var(--select);
  }

  p {
    margin: 4px 9px 0;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
