// A track's artists as links: to the artist page when the catalog knows the
// artist, otherwise to an artist search for the name (never plain text).
import { A } from "@solidjs/router";
import { For } from "solid-js";
import type { Track } from "../ipc";

export function artistHref(a: { id: string | null; name: string }): string {
  return a.id ? `/artist/${a.id}` : `/search?q=${encodeURIComponent(a.name)}&f=artists`;
}

export default function ArtistLinks(p: { track: Track; class?: string }) {
  return (
    <For each={p.track.artists}>
      {(a, i) => (
        <>
          {i() > 0 && ", "}
          <A href={artistHref(a)} data-ui="plain-link" class={p.class}>
            {a.name}
          </A>
        </>
      )}
    </For>
  );
}
