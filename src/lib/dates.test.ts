import assert from 'node:assert/strict'
import { test } from 'node:test'
import { addDays, addMonths, label, monthDays, nextMonday, rangeLabel } from './dates.ts'

const today = '2026-12-22' // a Tuesday

test('labels', () => {
  const cases = {
    '2026-12-22': 'Hari ini', '2026-12-23': 'Besok', '2026-12-21': 'Kemarin',
    '2026-12-25': 'Jumat', '2026-12-28': 'Senin', '2026-12-29': '29 Des', '2027-01-03': '3 Jan 2027',
  }
  for (const [date, expected] of Object.entries(cases)) assert.equal(label(date, today), expected)
})

test('ranges', () => {
  // The formatter puts thin spaces around the dash.
  const range = (from: string, until: string) => rangeLabel(from, until, today).replace(/\s/g, ' ')
  assert.equal(range('2026-12-01', '2026-12-24'), '1–24 Des')
  assert.equal(range('2026-11-30', '2026-12-02'), '30 Nov – 2 Des')
  assert.equal(range('2027-01-01', '2027-01-22'), '1–22 Jan 2027')
  assert.equal(range('2026-12-28', '2027-01-05'), '28 Des 2026 – 5 Jan 2027')
})

test('arithmetic crosses months, years and leap days', () => {
  assert.equal(addDays('2026-12-31', 1), '2027-01-01')
  assert.equal(addDays('2028-02-28', 1), '2028-02-29')
  assert.equal(nextMonday(today), '2026-12-28')
  assert.equal(nextMonday('2026-12-28'), '2027-01-04')
  assert.equal(nextMonday('2026-12-27'), '2026-12-28')
})

test('months start on Monday and cover whole weeks', () => {
  assert.equal(addMonths('2026-12', 1), '2027-01')
  assert.equal(addMonths('2027-01', -1), '2026-12')
  // [first day shown, last day shown, days]; February 2027 is exactly four weeks.
  const cases = { '2026-12': ['2026-11-30', '2027-01-03', 35], '2027-02': ['2027-02-01', '2027-02-28', 28], '2026-08': ['2026-07-27', '2026-09-06', 42] }
  for (const [month, expected] of Object.entries(cases)) {
    const days = monthDays(month)
    assert.deepEqual([days[0], days.at(-1), days.length], expected)
  }
})
