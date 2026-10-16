// What the listener asked not to hear: hidden songs, artists they're not
// interested in, and the explicit filter (Rust applies them to mixes,
// autoplay, the DJ, recommendations and playing lists).
import { createSignal } from "solid-js";
import { t } from "../i18n";
import { type Hidden, type HiddenTrack, ipc, type Track } from "../ipc";
import { showToast } from "./ui";

interface HiddenState {
  tracks: HiddenTrack[];
  artists: string[];
  explicit: boolean;
}

const [hidden, setHiddenState] = createSignal<HiddenState>({
  tracks: [],
  artists: [],
  explicit: false,
});

/** Every field present (Rust may leave defaults out). */
function setHidden(h: Hidden) {
  setHiddenState({ tracks: h.tracks ?? [], artists: h.artists ?? [], explicit: !!h.explicit });
}

export { hidden };

export async function loadHidden() {
  try {
    setHidden(await ipc.libHidden());
  } catch {
    // Keeps the empty list: nothing hidden.
  }
}

export const isTrackHidden = (id: string) => hidden().tracks.some((x) => x.id === id);
export const isArtistHidden = (name: string) => hidden().artists.includes(name.toLowerCase());

export async function hideTrack(track: Track, hide: boolean) {
  setHidden(await ipc.libHideTrack(track, hide));
  if (hide) showToast(t("hidden.trackHidden", { title: track.title }), "success");
}

export async function hideArtist(name: string, hide: boolean) {
  setHidden(await ipc.libHideArtist(name, hide));
  if (hide) showToast(t("hidden.artistHidden", { name }), "success");
}

export async function setHideExplicit(on: boolean) {
  setHidden(await ipc.libSetHideExplicit(on));
}
