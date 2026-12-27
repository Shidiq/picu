import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type View =
  | { kind: 'inbox' | 'today' | 'upcoming' | 'waiting' | 'all' | 'completed' }
  | { kind: 'project' | 'search'; arg: string }

/** Everything the main window can show. The two overviews need no tasks. */
export type Page = View | { kind: 'areas' | 'projects' }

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
  /** The task this one is a step of. */
  parent: string | null
  complete: boolean
  /** The repetition in words, empty if there is none. */
  repeats: string
  /** Local date and time of the due date. */
  date: string | null
  time: string | null
  /** Shown right below its parent. */
  nested: boolean
  parent_title: string | null
  /** Completed and all subtasks. */
  steps: [number, number]
}

export interface Project {
  id: string
  name: string
  area: boolean
  complete: boolean
  /** Active and completed tasks. */
  count: number
  done: number
  /** For example `20 RESEARCH`. */
  category: string | null
  due: string | null
  /** The color of an area. Chosen by the UI, see `hues` in list.ts. */
  hue?: number
}

export interface Sidebar {
  today: string
  counts: { inbox: number; today: number; upcoming: number; waiting: number; all: number }
  projects: Project[]
  /** Whether Notion has the property that links subtasks. */
  subtasks: boolean
  statuses: string[]
  priorities: string[]
  tags: string[]
}

/** A project or a task to pick in the edit form. */
export interface Choice {
  id: string
  name: string
  hint: string
  /** What the edited task's projects become with this choice. */
  projects: string[]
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
  | { cmd: 'add'; text: string; ignored: string[]; view: View; parent?: string }
  | { cmd: 'subtasks'; id: string }
  | { cmd: 'find_project'; query: string }
  | { cmd: 'find_parent'; id: string; query: string }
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
      /** Empty to remove it. */
      priority?: string
      tags?: string[]
      /** Empty for the Inbox. */
      projects?: string[]
      /** Empty to make it a task of its own. */
      parent?: string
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

/** Status of the Todoist mirror, null if it is off, after switching it if `on` is given. */
export function todoist(on?: boolean): Promise<Status | null> {
  return native ? invoke('todoist', { on }) : Promise.resolve(null)
}

/** Status of the calendar, null if it is off, after switching it if `on` is given. */
export function calendar(on?: boolean): Promise<Status | null> {
  return native ? invoke('calendar', { on }) : Promise.resolve(null)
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

/** Follows the shell: sync status of Notion, Todoist and Calendar, store changes made by sync, and the menu items Undo, Settings and Help. */
export function follow(
  onStatus: (status: Status) => void,
  onTodoist: (status: Status | null) => void,
  onCalendar: (status: Status | null) => void,
  onChange: () => void,
  onUndo: () => void,
  onDialog: (kind: 'settings' | 'tutorial' | 'keys') => void,
) {
  if (!native) return
  // The Quick Add panel has its own Undo.
  listen('undo', () => document.hasFocus() && onUndo())
  listen<'settings' | 'tutorial' | 'keys'>('dialog', (event) => onDialog(event.payload))
  listen<Status>('status', (event) => onStatus(event.payload))
  listen<Status | null>('todoist', (event) => onTodoist(event.payload))
  listen<Status | null>('calendar', (event) => onCalendar(event.payload))
  listen('changed', onChange)
  invoke<Status>('status').then(onStatus)
  todoist().then(onTodoist)
  calendar().then(onCalendar)
  document.addEventListener('visibilitychange', () => {
    invoke('visible', { visible: !document.hidden })
  })
}
