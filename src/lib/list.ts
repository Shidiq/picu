// What the open list shows of its rows: filters and order. The core decides which tasks belong to a list.
import type { Project, Task } from './backend.ts'
import { daysBetween, label, rangeLabel } from './dates.ts'

export type Due = '' | 'overdue' | 'today' | 'week' | 'later' | 'none'
export type Layout = 'list' | 'board' | 'calendar'
export type Sort = 'default' | 'priority' | 'title'

/** Empty strings do not filter. */
export interface Filter {
  /** The name of a priority, or `none`. */
  priority: string
  due: Due
  /** A project ID, or a tag after `@`. */
  place: string
}

export const NO_FILTER: Filter = { priority: '', due: '', place: '' }

/** The day after which a task is late: the last one of a range. Nothing else may decide that. */
export const deadline = (task: Task) => task.until ?? task.date

/** "Besok 14:00", "1–22 Jan". Empty without a date. */
export function dueLabel(task: Task, today: string): string {
  if (!task.date) return ''
  const days = task.until ? rangeLabel(task.date, task.until, today) : label(task.date, today)
  return task.time ? `${days} ${task.time}` : days
}

export function dueKind(date: string | null, today: string): Due {
  if (!date) return 'none'
  const days = daysBetween(today, date)
  if (days < 0) return 'overdue'
  if (days === 0) return 'today'
  return days <= 7 ? 'week' : 'later'
}

export function matches(task: Task, { priority, due, place }: Filter, today: string): boolean {
  return (
    (!priority || (task.priority ?? 'none') === priority) &&
    (!due || dueKind(deadline(task), today) === due) &&
    (!place || (place.startsWith('@') ? task.tags.includes(place.slice(1)) : task.projects.includes(place)))
  )
}

const byTitle = new Intl.Collator('id', { numeric: true })

/** Filters and sorts. Subtasks move with their parent, and stand on their own once it is filtered out. */
export function arrange(rows: Task[], filter: Filter, sort: Sort, priorities: string[], today: string): Task[] {
  const families: Task[][] = []
  let hasParent = false
  for (const task of rows) {
    const kept = matches(task, filter, today)
    if (!task.nested) hasParent = kept
    if (!kept) continue
    if (task.nested && hasParent) families.at(-1)!.push(task)
    else families.push([task.nested ? { ...task, nested: false } : task])
  }
  const rank = ({ priority }: Task) => {
    const at = priority ? priorities.indexOf(priority) : -1
    return at < 0 ? priorities.length : at
  }
  if (sort === 'priority') families.sort(([a], [b]) => rank(a!) - rank(b!))
  if (sort === 'title') families.sort(([a], [b]) => byTitle.compare(a!.title, b!.title))
  return families.flat()
}

export interface Column {
  name: string
  status: string | null
  /** Whether tasks can be moved here. */
  target: boolean
  rows: Task[]
}

export const DONE = 'Done'

/**
 * The columns of the board of Today. A dated task that is set to `Not started` becomes `Backlog` in the core, so that
 * status, like every unknown one, only has a column while a task has it, and takes none.
 */
export function columns(rows: Task[], statuses: string[]): Column[] {
  const targets = ['Backlog', 'In progress', 'Waiting for'].filter((status) => statuses.includes(status))
  const others = new Set(rows.map((r) => r.status).filter((status) => !status || !targets.includes(status)))
  const column = (status: string | null, target: boolean): Column => ({
    name: status ?? 'Tanpa status',
    status,
    target,
    rows: rows.filter((r) => r.status === status),
  })
  return [
    ...[...others].map((status) => column(status, false)),
    ...targets.map((status) => column(status, true)),
    // Always empty: a finished task leaves Today.
    { name: 'Selesai', status: DONE, target: true, rows: [] },
  ]
}

/** Projects worth listing: open ones, and closed ones that still have active tasks. */
export const listed = (projects: Project[], area: boolean) =>
  projects.filter((p) => p.area === area && (!p.complete || p.count))

/** `20 RESEARCH` as "Research". The number only sorts. */
export function categoryName(category: string): string {
  const name = category.replace(/^\d+\s+/, '')
  return name.charAt(0).toUpperCase() + name.slice(1).toLowerCase()
}

const HUES = 8

/** A color for every ID. The ones chosen before stay, new ones take the color used least. */
export function hues(ids: string[], saved: Record<string, number>): Record<string, number> {
  const chosen = { ...saved }
  const uses = Array.from({ length: HUES }, (_, hue) => Object.values(saved).filter((h) => h === hue).length)
  for (const id of ids) {
    if (chosen[id] !== undefined) continue
    chosen[id] = uses.indexOf(Math.min(...uses))
    uses[chosen[id]]!++
  }
  return chosen
}
