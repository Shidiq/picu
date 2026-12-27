import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { Task } from './backend.ts'
import { arrange, categoryName, columns, dueKind, hues, NO_FILTER, type Filter, type Sort } from './list.ts'

const today = '2026-12-22'
const task = (id: string, more: Partial<Task> = {}) =>
  ({ id, title: id, priority: null, projects: [], tags: [], date: null, nested: false, ...more }) as Task

const rows = [
  task('c', { date: '2026-12-20', projects: ['p'] }),
  task('c1', { nested: true, priority: 'Tinggi', tags: ['meeting'] }),
  task('b', { date: today, priority: 'Sedang' }),
  task('a10', { date: '2026-12-29', priority: 'Tinggi' }),
  task('a9', { date: '2026-12-30' }),
]
const ids = (filter: Partial<Filter>, sort: Sort = 'default') =>
  arrange(rows, { ...NO_FILTER, ...filter }, sort, ['Tinggi', 'Sedang', 'Rendah'], today).map((r) => r.id).join(' ')

test('due dates', () => {
  const cases = { '2026-12-21': 'overdue', '2026-12-22': 'today', '2026-12-29': 'week', '2026-12-30': 'later' }
  for (const [date, expected] of Object.entries(cases)) assert.equal(dueKind(date, today), expected)
  assert.equal(dueKind(null, today), 'none')
})

test('filters combine', () => {
  assert.equal(ids({}), 'c c1 b a10 a9')
  assert.equal(ids({ priority: 'Tinggi' }), 'c1 a10')
  assert.equal(ids({ priority: 'none' }), 'c a9')
  assert.equal(ids({ priority: 'Tinggi', due: 'week' }), 'a10')
  assert.equal(ids({ place: 'p' }), 'c')
  assert.equal(ids({ place: '@meeting' }), 'c1')
})

test('sorting keeps subtasks below their parent', () => {
  assert.equal(ids({}, 'priority'), 'a10 b c c1 a9')
  assert.equal(ids({}, 'title'), 'a9 a10 b c c1')
})

test('a subtask without its parent is no longer indented', () => {
  const [alone] = arrange(rows, { ...NO_FILTER, place: '@meeting' }, 'default', [], today)
  assert.equal(alone!.nested, false)
  assert.equal(rows[1]!.nested, true)
})

test('the board has a column per status, and shows statuses it cannot set', () => {
  const statuses = ['Not started', 'Backlog', 'In progress', 'Waiting for', 'Done', 'Delegate', 'Decluter']
  const board = (rows: Task[], options = statuses) =>
    columns(rows, options).map((c) => `${c.name}${c.target ? '' : '!'}:${c.rows.map((r) => r.id).join(' ')}`)
  assert.deepEqual(board([]), ['Backlog:', 'In progress:', 'Waiting for:', 'Selesai:'])
  const tasks = [
    task('a', { status: 'Waiting for' }),
    task('b', { status: 'Not started' }),
    task('c', { status: 'Backlog' }),
    task('d', { status: null }),
    task('e', { status: 'Waiting for' }),
  ]
  assert.deepEqual(board(tasks), ['Not started!:b', 'Tanpa status!:d', 'Backlog:c', 'In progress:', 'Waiting for:a e', 'Selesai:'])
  // A status that Notion does not have is never offered, and its tasks stay visible.
  assert.deepEqual(board([task('a', { status: 'Backlog' })], ['Done']), ['Backlog!:a', 'Selesai:'])
})

test('areas keep their color when others come and go', () => {
  const first = hues(['a', 'b', 'c'], {})
  assert.deepEqual(first, { a: 0, b: 1, c: 2 })
  assert.deepEqual(hues(['new', 'a', 'c'], first), { ...first, new: 3 })
  // The ninth has to share.
  assert.equal(hues([...'abcdefghi'], {}).i, 0)
})

test('category names', () => {
  assert.equal(categoryName('20 RESEARCH'), 'Research')
  assert.equal(categoryName('SPACE'), 'Space')
})
