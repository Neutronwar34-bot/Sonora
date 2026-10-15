// Release notifications (new album from an artist) lead to the album: the
// notification itself can't carry a link on every platform, but tapping it
// brings Sonora to the front, so coming back shortly after one opens it.
// When the app was already in front, a toast says what came out.
import { useNavigate } from "@solidjs/router";
import { onCleanup, onMount } from "solid-js";
import { t } from "../i18n";
import { events } from "../ipc";
import { showToast } from "../stores/ui";

/** How long after the notification coming back still means "open it". */
const OPEN_WITHIN_MS = 3 * 60 * 1000;

export default function ReleaseLink() {
  const navigate = useNavigate();
  let pending: { id: string; at: number } | null = null;
  const away = () => document.hidden || !document.hasFocus();
  const back = () => {
    if (!pending || away()) return;
    const { id, at } = pending;
    pending = null;
    if (Date.now() - at < OPEN_WITHIN_MS) navigate(`/album/${id}`);
  };
  onMount(() => {
    let unlisten: (() => void) | undefined;
    void events.releaseAnnounced
      .listen((e) => {
        const r = e.payload;
        if (away()) {
          pending = { id: r.album_id, at: Date.now() };
        } else {
          showToast(t("releases.toast", { artist: r.artist, title: r.title }), "info", 6000);
        }
      })
      .then((u) => {
        unlisten = u;
      })
      .catch(() => undefined);
    window.addEventListener("focus", back);
    document.addEventListener("visibilitychange", back);
    onCleanup(() => {
      unlisten?.();
      window.removeEventListener("focus", back);
      document.removeEventListener("visibilitychange", back);
    });
  });
  return null;
}
