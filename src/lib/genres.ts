// Orders YouTube Music's genre and mood tiles by the listener's taste (T5.9):
// genres they play first (heaviest first), moods and unknown tiles next, and
// genres they never play last ("I don't listen to reggaeton").
import type { GenreWeight } from "../ipc";

/** Words in tile titles (Spanish and English) for each canonical genre id. */
const KEYWORDS: Record<string, string[]> = {
  reggaeton: ["reggaet", "reguet", "urbano", "dembow", "perreo"],
  kpop: ["k-pop", "kpop", "corea", "korea"],
  jpop: ["j-pop", "jpop", "anime", "japón", "japan", "j-rock"],
  metal: ["metal"],
  punk: ["punk", "emo"],
  hiphop: ["hip hop", "hip-hop", "rap", "trap"],
  rnb: ["r&b", "rnb", "soul", "funk"],
  electronic: ["electr", "dance", "edm", "house", "techno"],
  indie: ["indie", "alternativ"],
  rock: ["rock"],
  latin: ["latin", "salsa", "cumbia", "bachata", "regional", "mexican", "tropical", "vallenato"],
  jazz: ["jazz", "blues"],
  classical: [
    "clásica",
    "clasica",
    "classical",
    "orquest",
    "orchestr",
    "banda sonora",
    "soundtrack",
  ],
  country: ["country"],
  folk: ["folk", "acústic", "acoustic"],
  reggae: ["reggae", "ska"],
  christian: ["cristian", "christian", "gospel", "worship", "alabanza"],
  pop: ["pop"],
};

/** The canonical genre a tile title names, if any (most specific first). */
export function genreOfTitle(title: string): string | null {
  const lower = title.toLowerCase();
  for (const [genre, words] of Object.entries(KEYWORDS)) {
    if (words.some((w) => lower.includes(w))) return genre;
  }
  return null;
}

/**
 * Stable sort: tiles of the listener's genres by weight, then neutral tiles
 * (moods, unknown genres) in their original order, then genres never played.
 * Without taste data the order is unchanged.
 */
export function orderByTaste<T extends { title: string }>(tiles: T[], taste: GenreWeight[]): T[] {
  if (taste.length === 0) return tiles;
  const weight = new Map(taste.map((g) => [g.genre, g.weight]));
  const rank = (tile: T, index: number): [number, number] => {
    const g = genreOfTitle(tile.title);
    if (g == null) return [1, index];
    const w = weight.get(g);
    return w != null && w > 0 ? [0, -w] : [2, index];
  };
  return tiles
    .map((tile, i) => ({ tile, r: rank(tile, i), i }))
    .sort((a, b) => a.r[0] - b.r[0] || a.r[1] - b.r[1] || a.i - b.i)
    .map((x) => x.tile);
}
