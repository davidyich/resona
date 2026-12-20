export function calendarLanes<T extends { start: number; end: number }>(
  items: T[],
  first: number,
  last: number,
) {
  const intervals = items
    .map((item) => ({
      item,
      start: Math.max(first, item.start),
      end: Math.min(last, item.end),
    }))
    .sort((a, b) => a.start - b.start || b.end - a.end)
  const groups: { ends: number[]; items: ((typeof intervals)[number] & { column: number })[] }[] = []
  let groupEnd = -Infinity
  for (const interval of intervals) {
    const { start, end } = interval
    if (start >= groupEnd) groups.push({ ends: [], items: [] })
    const group = groups.at(-1)!
    let column = group.ends.findIndex((previous) => previous <= start)
    if (column < 0) column = group.ends.length
    group.ends[column] = end
    groupEnd = Math.max(groupEnd, end)
    group.items.push({ ...interval, column })
  }
  return groups
}
