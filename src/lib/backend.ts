import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type View =
  | { kind: 'inbox' | 'today' | 'upcoming' | 'waiting' | 'completed' }
  | { kind: 'project' | 'search'; arg: string }

export interface Task {
  id: string
  url: string | null
  title: string
  status: string | null
  priority: string | null
  projects: string[]
  tags: string[]
  note: string
  recurrence: string
  complete: boolean
  /** The repetition in words, empty if there is none. */
  repeats: string
  /** Local date and time of the due date. */
  date: string | null
  time: string | null
}

export interface Project {
  id: string
  name: string
  area: boolean
  complete: boolean
  count: number
}

export interface Sidebar {
  today: string
  counts: { inbox: number; today: number; upcoming: number; waiting: number }
  projects: Project[]
  statuses: string[]
  priorities: string[]
  tags: string[]
}

export type Status =
  | { state: 'synced' }
  | { state: 'pending' | 'offline'; count: number }
  | { state: 'failed'; count: number; reason: string }

export interface Details {
  problems: { task_id: string; title: string; reason: string; is_new: boolean }[]
  conflicts: { title: string; field: string; kept: unknown; overwritten: unknown; at: number }[]
}

/** A task line as the core understands it. Offsets are UTF-16, like those of JavaScript strings. */
export interface Parsed {
  title: string
  date: string | null
  time: string | null
  project: string | null
  tags: string[]
  priority: string | null
  recurrence: string | null
  tokens: { kind: string; start: number; end: number }[]
  suggestions: { start: number; end: number; names: string[] } | null
}

export interface Added {
  id: string
  title: string
  /** The project it went to, or "Inbox". */
  place: string
}

/** What completing a task led to. */
export interface Completed {
  next: Task | null
  /** It repeats by a rule Picu does not understand, so nothing follows. */
  unknown_rule: boolean
}

export type Command =
  | { cmd: 'sidebar' | 'undo' | 'details' | 'retry' | 'refresh' }
  | { cmd: 'view'; view: View }
  | { cmd: 'parse'; text: string; ignored: string[]; caret: number }
  | { cmd: 'add'; text: string; ignored: string[]; view: View }
  | { cmd: 'complete' | 'reopen' | 'drop_failed'; id: string }
  | { cmd: 'reschedule'; ids: string[]; date: string | null; time: string | null }
  | { cmd: 'move'; id: string; project: string | null }
  | { cmd: 'prioritize'; id: string; priority: string | null }
  | {
      cmd: 'update'
      id: string
      title?: string
      note?: string
      status?: string
      tags?: string[]
      due?: { date: string | null; time: string | null }
      repeat?: string
    }

export const native = '__TAURI_INTERNALS__' in window

export async function call<T = null>(command: Command): Promise<T> {
  if (native || !import.meta.env.DEV) return invoke<T>('call', { command })
  const response = await fetch('/api', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(command),
  })
  const body = await response.json()
  if (!response.ok) throw body
  return body
}

export function openInNotion(url: string): Promise<void> {
  return native ? invoke('open_in_notion', { url }) : Promise.resolve()
}

/** Whether Picu opens at login, after changing it if `on` is given. */
export function loginItem(on?: boolean): Promise<boolean> {
  return native ? invoke('login_item', { on }) : Promise.resolve(false)
}

/** The Quick Add shortcut in readable form, after changing it if `keys` is given. */
export function shortcut(keys?: string): Promise<string> {
  return native ? invoke('shortcut', { keys }) : Promise.resolve('⌃⌥Space')
}

/** The Quick Add panel's side of the shell. `onshow` gets the current date. */
export function quick(onshow: (today: string) => void) {
  if (!native) {
    setTimeout(() => onshow(new Date().toLocaleDateString('sv')))
    return { hide() {}, resize(_height: number) {} }
  }
  listen<string>('quick', (event) => onshow(event.payload))
  listen('undo', () => document.hasFocus() && document.execCommand('undo'))
  return {
    hide: () => void invoke('quick_hide'),
    resize: (height: number) => void invoke('quick_resize', { height }),
  }
}

/** Follows the shell: sync status, store changes made by sync, and the menu items Undo and Help. */
export function follow(
  onStatus: (status: Status) => void,
  onChange: () => void,
  onUndo: () => void,
  onHelp: (topic: 'tutorial' | 'keys') => void,
) {
  if (!native) return
  // The Quick Add panel has its own Undo.
  listen('undo', () => document.hasFocus() && onUndo())
  listen<'tutorial' | 'keys'>('help', (event) => onHelp(event.payload))
  listen<Status>('status', (event) => onStatus(event.payload))
  listen('changed', onChange)
  invoke<Status>('status').then(onStatus)
  document.addEventListener('visibilitychange', () => {
    invoke('visible', { visible: !document.hidden })
  })
}
