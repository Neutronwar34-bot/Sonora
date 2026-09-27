// Loose text matching for the command palette: case and accents ignored,
// every word of the query must appear somewhere in the text.

export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** Best place for one query word in `hay`: text start 3, word start 2, inside a
 *  word 1, plus 1 when the word is complete there. 0 = absent. */
function wordScore(hay: string, word: string): number {
  let best = 0;
  for (let i = hay.indexOf(word); i >= 0; i = hay.indexOf(word, i + 1)) {
    const start = i === 0 ? 3 : /\s/.test(hay[i - 1] ?? "") ? 2 : 1;
    const end = i + word.length;
    const whole = end === hay.length || /\s/.test(hay[end] ?? "") ? 1 : 0;
    best = Math.max(best, start + whole);
  }
  return best;
}

/** 0 = no match; higher is better (prefix of the text, word starts, whole words). */
export function matchScore(text: string, query: string): number {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return 1;
  const hay = fold(text);
  let score = 0;
  for (const w of words) {
    const s = wordScore(hay, w);
    if (s === 0) return 0;
    score += s;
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
