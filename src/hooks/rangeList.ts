// Rows loaded on demand for virtualized lists: the list reports its visible
// range and only the pages around it are fetched (docs/03-rendimiento.md:
// "la interfaz pide filas por rangos, nunca listas completas").
import { createSignal } from "solid-js";

export const PAGE = 100;

export interface RangeList<T> {
  /** Sparse rows: `undefined` until their page arrives. */
  rows: () => (T | undefined)[];
  count: () => number;
  loaded: () => boolean;
  /** Feed it the list's visible range. */
  onRange: (start: number, end: number) => void;
  /** Fetches `[from, to)` directly (e.g. to play rows that aren't loaded yet). */
  slice: (from: number, to: number) => Promise<T[]>;
  /** Loads every page of `[from, to)` into `rows` (e.g. before acting on "select all"). */
  loadRows: (from: number, to: number) => Promise<void>;
  /** Re-reads the count and the pages already loaded (keeps rows on screen). */
  reload: () => Promise<void>;
}

export function createRangeList<T>(
  fetchCount: () => Promise<number>,
  fetchRange: (offset: number, limit: number) => Promise<T[]>,
): RangeList<T> {
  const [rows, setRows] = createSignal<(T | undefined)[]>([]);
  const [loaded, setLoaded] = createSignal(false);
  const pages = new Map<number, Promise<void>>();
  let generation = 0;
  let visible: [number, number] = [0, PAGE];

  const loadPage = (page: number) => {
    const existing = pages.get(page);
    if (existing) return existing;
    const gen = generation;
    const job = fetchRange(page * PAGE, PAGE).then(
      (items) => {
        if (gen !== generation) return;
        setRows((prev) => {
          const next = prev.slice();
          items.forEach((item, i) => {
            if (page * PAGE + i < next.length) next[page * PAGE + i] = item;
          });
          return next;
        });
      },
      (e) => {
        pages.delete(page);
        console.error(e);
      },
    );
    pages.set(page, job);
    return job;
  };

  const ensure = (start: number, end: number) => {
    const total = rows().length;
    if (total === 0) return Promise.resolve();
    const first = Math.max(0, Math.floor((start - PAGE / 2) / PAGE));
    const last = Math.min(Math.floor((total - 1) / PAGE), Math.floor((end + PAGE / 2) / PAGE));
    const jobs: Promise<void>[] = [];
    for (let p = first; p <= last; p++) jobs.push(loadPage(p));
    return Promise.all(jobs).then(() => undefined);
  };

  const reload = async () => {
    let n: number;
    try {
      n = await fetchCount();
    } catch (e) {
      console.error(e);
      setLoaded(true);
      return;
    }
    generation++;
    pages.clear();
    // Keep the current rows visible until fresh pages replace them.
    setRows((prev) => Array.from({ length: n }, (_, i) => prev[i]));
    setLoaded(true);
    await ensure(visible[0], visible[1]);
  };

  return {
    rows,
    count: () => rows().length,
    loaded,
    onRange: (start, end) => {
      visible = [start, end];
      void ensure(start, end);
    },
    slice: async (from, to) => {
      const out: T[] = [];
      for (let off = Math.max(0, from); off < to; off += 500) {
        out.push(...(await fetchRange(off, Math.min(500, to - off))));
      }
      return out;
    },
    loadRows: (from, to) => {
      const total = rows().length;
      const jobs: Promise<void>[] = [];
      const last = Math.min(to, total) - 1;
      for (let p = Math.floor(Math.max(0, from) / PAGE); p * PAGE <= last; p++) {
        jobs.push(loadPage(p));
      }
      return Promise.all(jobs).then(() => undefined);
    },
    reload,
  };
}
