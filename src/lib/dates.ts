// Dates are plain `YYYY-MM-DD` strings; UTC arithmetic keeps them free of time zones.

const DAY = 86_400_000
const MONTHS = ['jan', 'feb', 'mar', 'apr', 'mei', 'jun', 'jul', 'agu', 'sep', 'okt', 'nov', 'des']

const parse = (date: string) => Date.parse(`${date}T00:00:00Z`)

export function addDays(date: string, days: number): string {
  return new Date(parse(date) + days * DAY).toISOString().slice(0, 10)
}

export function daysBetween(from: string, to: string): number {
  return Math.round((parse(to) - parse(from)) / DAY)
}

const format = (date: string, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat('id-ID', { ...options, timeZone: 'UTC' }).format(parse(date))

/** "Hari ini", "Besok", "Jumat", "25 Des", "3 Jan 2028" */
export function label(date: string, today: string): string {
  const days = daysBetween(today, date)
  if (days === 0) return 'Hari ini'
  if (days === 1) return 'Besok'
  if (days === -1) return 'Kemarin'
  if (days > 1 && days < 7) return format(date, { weekday: 'long' })
  const year = date.slice(0, 4) === today.slice(0, 4) ? undefined : ('numeric' as const)
  return format(date, { day: 'numeric', month: 'short', year })
}

/** "Jumat, 25 Desember" */
export function longLabel(date: string): string {
  return format(date, { weekday: 'long', day: 'numeric', month: 'long' })
}

export function nextMonday(today: string): string {
  const weekday = new Date(parse(today)).getUTCDay()
  return addDays(today, ((8 - weekday) % 7) || 7)
}

/**
 * Reads `25/12`, `25/12/2027`, `25 des`, `2026-12-25`, each with an optional `14:00` or `14.30`.
 * Without a year the next occurrence is meant.
 */
export function parseDate(input: string, today: string): { date: string; time: string | null } | null {
  const text = input.trim().toLowerCase()
  const found = text.match(
    /^(?:(\d{4})-(\d{1,2})-(\d{1,2})|(\d{1,2})(?:\/(\d{1,2})|\s+([a-z]{3})[a-z]*)(?:[/\s](\d{4}))?)(?:\s+(\d{1,2})[:.](\d{2}))?$/,
  )
  if (!found) return null
  const [, isoYear, isoMonth, isoDay, day, month, monthName, year, hour, minute] = found
  const m = Number(isoMonth ?? month ?? MONTHS.indexOf(monthName ?? '') + 1)
  const d = Number(isoDay ?? day)
  const on = (y: number) => {
    const date = `${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`
    const at = parse(date)
    return Number.isNaN(at) || new Date(at).toISOString().slice(0, 10) !== date ? null : date
  }
  const thisYear = Number(today.slice(0, 4))
  const given = isoYear ?? year
  let date = on(given ? Number(given) : thisYear)
  if (!given && (!date || date < today)) date = on(thisYear + 1) ?? date
  if (!date) return null
  if (hour === undefined) return { date, time: null }
  if (Number(hour) > 23 || Number(minute) > 59) return null
  return { date, time: `${hour.padStart(2, '0')}:${minute}` }
}
