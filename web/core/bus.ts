// Event bus between the web core and the UI (the web's `player-state-changed`,
// `queue-changed`, `library-changed`…).
type Listener = (e: { event: string; id: number; payload: unknown }) => void;

const listeners = new Map<string, Set<Listener>>();
let seq = 0;

export function listenBus(name: string, cb: Listener): () => void {
  let set = listeners.get(name);
  if (!set) {
    set = new Set();
    listeners.set(name, set);
  }
  set.add(cb);
  return () => set?.delete(cb);
}

export function emitBus(name: string, payload: unknown): void {
  const set = listeners.get(name);
  if (!set) return;
  const e = { event: name, id: ++seq, payload };
  for (const cb of [...set]) {
    try {
      cb(e);
    } catch (err) {
      console.error(`listener of ${name} failed`, err);
    }
  }
}
