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

export type Command =
  | { cmd: 'sidebar' | 'undo' | 'details' | 'retry' | 'refresh' }
  | { cmd: 'view'; view: View }
  | { cmd: 'add'; title: string; view: View }
  | { cmd: 'complete' | 'reopen' | 'drop_failed'; id: string }
  | { cmd: 'reschedule'; ids: string[]; date: string | null; time: string | null }
  | { cmd: 'move'; id: string; project: string | null }
  | { cmd: 'prioritize'; id: string; priority: string | null }
  | { cmd: 'update'; id: string; title?: string; note?: string; status?: string; tags?: string[] }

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

/** Follows the shell: sync status, store changes made by sync, and the Undo menu item. */
export function follow(onStatus: (status: Status) => void, onChange: () => void, onUndo: () => void) {
  if (!native) return
  listen('undo', onUndo)
  listen<Status>('status', (event) => onStatus(event.payload))
  listen('changed', onChange)
  invoke<Status>('status').then(onStatus)
  document.addEventListener('visibilitychange', () => {
    invoke('visible', { visible: !document.hidden })
  })
}
