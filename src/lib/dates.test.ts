import assert from 'node:assert/strict'
import { test } from 'node:test'
import { addDays, label, nextMonday } from './dates.ts'

const today = '2026-12-22' // a Tuesday

test('labels', () => {
  const cases = {
    '2026-12-22': 'Hari ini', '2026-12-23': 'Besok', '2026-12-21': 'Kemarin',
    '2026-12-25': 'Jumat', '2026-12-28': 'Senin', '2026-12-29': '29 Des', '2027-01-03': '3 Jan 2027',
  }
  for (const [date, expected] of Object.entries(cases)) assert.equal(label(date, today), expected)
})

test('arithmetic crosses months, years and leap days', () => {
  assert.equal(addDays('2026-12-31', 1), '2027-01-01')
  assert.equal(addDays('2028-02-28', 1), '2028-02-29')
  assert.equal(nextMonday(today), '2026-12-28')
  assert.equal(nextMonday('2026-12-28'), '2027-01-04')
  assert.equal(nextMonday('2026-12-27'), '2026-12-28')
})
