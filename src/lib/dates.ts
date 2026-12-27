// Dates are plain `YYYY-MM-DD` strings; UTC arithmetic keeps them free of time zones.

const DAY = 86_400_000

const parse = (date: string) => Date.parse(`${date}T00:00:00Z`)

export function addDays(date: string, days: number): string {
  return new Date(parse(date) + days * DAY).toISOString().slice(0, 10)
}

export function daysBetween(from: string, to: string): number {
  return Math.round((parse(to) - parse(from)) / DAY)
}

/** Making a formatter is slow, and a list needs one for every row. */
const formatter = (options: Intl.DateTimeFormatOptions) => {
  const { format } = new Intl.DateTimeFormat('id-ID', { ...options, timeZone: 'UTC' })
  return (date: string) => format(parse(date))
}
const weekday = formatter({ weekday: 'long' })
const short = formatter({ day: 'numeric', month: 'short' })
const shortYear = formatter({ day: 'numeric', month: 'short', year: 'numeric' })
const long = formatter({ weekday: 'long', day: 'numeric', month: 'long' })
const monthYear = formatter({ month: 'long', year: 'numeric' })

/** "Hari ini", "Besok", "Jumat", "25 Des", "3 Jan 2028" */
export function label(date: string, today: string): string {
  const days = daysBetween(today, date)
  if (days === 0) return 'Hari ini'
  if (days === 1) return 'Besok'
  if (days === -1) return 'Kemarin'
  if (days > 1 && days < 7) return weekday(date)
  return date.slice(0, 4) === today.slice(0, 4) ? short(date) : shortYear(date)
}

/** "Jumat, 25 Desember" */
export function longLabel(date: string): string {
  return long(date)
}

export function nextMonday(today: string): string {
  return addDays(today, ((8 - new Date(parse(today)).getUTCDay()) % 7) || 7)
}

/** "Desember 2026" for `2026-12`. */
export function monthLabel(month: string): string {
  return monthYear(`${month}-01`)
}

export function addMonths(month: string, months: number): string {
  const [year, index] = month.split('-').map(Number) as [number, number]
  return new Date(Date.UTC(year, index - 1 + months)).toISOString().slice(0, 7)
}

/** Every day of the weeks that touch the month, Monday first. */
export function monthDays(month: string): string[] {
  const first = `${month}-01`
  const start = addDays(first, -((new Date(parse(first)).getUTCDay() + 6) % 7))
  const weeks = Math.ceil(daysBetween(start, `${addMonths(month, 1)}-01`) / 7)
  return Array.from({ length: weeks * 7 }, (_, i) => addDays(start, i))
}
