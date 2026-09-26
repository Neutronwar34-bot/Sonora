// Loose text matching for the command palette: case and accents ignored,
// every word of the query must appear somewhere in the text.

export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** 0 = no match; higher is better (prefix of the text, then word starts). */
export function matchScore(text: string, query: string): number {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return 1;
  const hay = fold(text);
  let score = 0;
  for (const w of words) {
    const i = hay.indexOf(w);
    if (i < 0) return 0;
    score += i === 0 ? 3 : /\s/.test(hay[i - 1] ?? "") ? 2 : 1;
  }
  return score;
}

/** Items whose label matches, best first (stable for equal scores). */
export function filterByQuery<T>(items: T[], label: (t: T) => string, query: string): T[] {
  return items
    .map((item, i) => ({ item, i, s: matchScore(label(item), query) }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s || a.i - b.i)
    .map((x) => x.item);
}
