import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export type View =
  | { kind: 'inbox' | 'today' | 'upcoming' | 'waiting' | 'all' | 'completed' }
  | { kind: 'project' | 'search'; arg: string }

/** Everything the main window can show. Only views have tasks. `week` counts from the current one. */
export type Page = View | { kind: 'areas' | 'projects' } | { kind: 'lectures'; week: number; tab?: LectureTab }

/** Parts of the Kuliah page. The week is where it opens. */
export type LectureTab = 'week' | 'open' | 'courses'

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
  /** The last day of a range, which is its deadline. */
  until: string | null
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

/** The `Status` of a lecture that took place. */
export const HELD = 'Terlaksana'

export interface Lecture {
  id: string
  url: string | null
  /** As in Notion, possibly empty. */
  title: string
  course: string
  /** ID of the course. */
  offering: string | null
  number: number | null
  date: string | null
  time: string | null
  end_time: string | null
  /** Last day of a range. */
  until: string | null
  topic: string
  note: string
  room: string
  mode: string | null
  status: string
  assignment: boolean
  material: string | null
  /** How a task that comes from it begins. */
  task: string
}

/** Where it belongs in the timetable. */
export const lecturePlace = ({ course, number }: Lecture) => (number === null ? course : `${course} pertemuan ${number}`)

export const lectureName = (lecture: Lecture) => lecture.title || lecturePlace(lecture)

/** "09:00–11:30", empty without a time of day. */
export const lectureHours = ({ time, end_time }: Lecture) => [time, end_time].filter(Boolean).join('–')

export interface LecturePage {
  /** Whether Notion was ever read. Until then an empty page says nothing. */
  ready: boolean
  today: string
  monday: string
  overdue: Lecture[]
  /** Today first. */
  days: { date: string; rows: Lecture[] }[]
  /** Everything that still has to take place, whatever the week. */
  open: { overdue: Lecture[]; ahead: Lecture[]; undated: Lecture[] }
  /** Where to begin, if there is something to write about. */
  selected: string | null
  undated: number
  /** The database in Notion. */
  url: string | null
  courses: {
    id: string
    name: string
    class: string | null
    schedule: string
    room: string
    students: number | null
    classroom: string | null
    drive: string | null
    held: number
  }[]
  statuses: string[]
  modes: string[]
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

export interface Conflict {
  title: string
  field: string
  kept: unknown
  overwritten: unknown
  at: number
}

export interface Details {
  problems: { task_id: string; title: string; reason: string; is_new: boolean }[]
  conflicts: Conflict[]
  /** Missing while the Kuliah page is off. */
  lectures?: {
    problems: { id: string; title: string; reason: string; changes: Record<string, unknown> }[]
    conflicts: Conflict[]
    /** Why they could not be read. */
    error?: string
  }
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
  /** The task is saved, but the lecture it came from could not be marked. */
  warning?: string
}

/** What completing a task led to. */
export interface Completed {
  next: Task | null
  /** It repeats by a rule Picu does not understand, so nothing follows. */
  unknown_rule: boolean
  /** On iPad and iPhone: Picu on the Mac makes the next one. */
  elsewhere: boolean
}

export type Command =
  | { cmd: 'sidebar' | 'undo' | 'details' | 'retry' | 'refresh' }
  | { cmd: 'view'; view: View }
  | { cmd: 'parse'; text: string; ignored: string[]; caret: number }
  | { cmd: 'add'; text: string; ignored: string[]; view: View; parent?: string; lecture?: string }
  | { cmd: 'subtasks'; id: string }
  | { cmd: 'find_project'; query: string }
  | { cmd: 'find_parent'; id: string; query: string }
  | { cmd: 'complete' | 'reopen' | 'drop_failed' | 'mark_lecture' | 'drop_lecture'; id: string }
  | { cmd: 'lectures'; week: number }
  | { cmd: 'edit_lecture'; id: string; topic?: string; note?: string; status?: string; mode?: string }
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
      /** `end` is the last of several whole days, and is ignored next to a time. */
      due?: { date: string | null; time: string | null; end: string | null }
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

/** Asks Notion for changes, and fails with the reason if it did not answer. */
export async function sync(): Promise<void> {
  if (!native) return
  let stop = () => {}
  try {
    await new Promise<void>((resolve, reject) => {
      listen<string | null>('refreshed', ({ payload }) => (payload === null ? resolve() : reject(payload)))
        // Asked only once someone listens, or a quick answer would be lost.
        .then((off) => ((stop = off), call({ cmd: 'refresh' })))
        .catch(reject)
    })
  } finally {
    stop()
  }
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

/** Status of the lectures, null if they are off, after switching them if `on` is given. */
export async function lectures(on?: boolean): Promise<Status | null> {
  if (native) return invoke('lectures', { on })
  // In a browser they are on if the development server has their database.
  return call({ cmd: 'lectures', week: 0 }).then(
    () => ({ state: 'synced' }),
    () => null,
  )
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

/** Follows the shell: sync status of Notion, Todoist, Calendar and the lectures, clicked reminders of lectures, store changes made by sync, and the menu items Undo, Settings and Help. */
export function follow(
  onStatus: (status: Status) => void,
  onTodoist: (status: Status | null) => void,
  onCalendar: (status: Status | null) => void,
  onLectures: (status: Status | null) => void,
  onLecture: (id: string) => void,
  onChange: () => void,
  onUndo: () => void,
  onDialog: (kind: 'settings' | 'tutorial' | 'keys') => void,
) {
  const askLectures = () => lectures().then(onLectures)
  if (!native) return void askLectures()
  // The Quick Add panel has its own Undo.
  listen('undo', () => document.hasFocus() && onUndo())
  listen<'settings' | 'tutorial' | 'keys'>('dialog', (event) => onDialog(event.payload))
  listen<Status>('status', (event) => onStatus(event.payload))
  listen<Status | null>('todoist', (event) => onTodoist(event.payload))
  listen<Status | null>('calendar', (event) => onCalendar(event.payload))
  // Asked again instead of taken from the event: a late answer to the switch would hide a newer status.
  listen('lectures', askLectures).then(askLectures)
  // The click may have started Picu, before anyone listened. So the shell keeps it until it is asked.
  const clicked = () => invoke<string | null>('clicked_lecture').then((id) => id && onLecture(id))
  listen('lecture', clicked)
  clicked()
  listen('changed', onChange)
  invoke<Status>('status').then(onStatus)
  todoist().then(onTodoist)
  calendar().then(onCalendar)
  document.addEventListener('visibilitychange', () => {
    invoke('visible', { visible: !document.hidden })
  })
}
