// Development-only view: 10 000 synthetic tracks to check virtualized scrolling.
import TrackList from "../components/TrackList";
import type { Track } from "../ipc";

export function fakeTracks(n: number): Track[] {
  return Array.from({ length: n }, (_, i) => ({
    video_id: `dev${String(i).padStart(8, "0")}`,
    title: `Canción de prueba ${i + 1}`,
    artists: [{ id: null, name: `Artista ${(i % 97) + 1}` }],
    album: { id: null, title: `Álbum ${(i % 311) + 1}` },
    duration_ms: 120_000 + ((i * 7919) % 240_000),
    thumbnail: null,
    explicit: i % 13 === 0,
    kind: "song",
    year: null,
  }));
}

export default function DevList() {
  const tracks = fakeTracks(10_000);
  return (
    <section data-ui="view">
      <h1>10 000 filas</h1>
      <TrackList tracks={tracks} context={{ kind: "tracks" }} label="dev" />
    </section>
  );
}
