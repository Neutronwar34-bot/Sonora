// "Añadir a playlist" like Spotify's: a search box, "New playlist" and every
// playlist the listener can add to, in a list that scrolls, with the ones
// that already have the song(s) marked. It replaced a context menu that
// listed hundreds of playlists without scrolling (and also offered the
// generated mixes, which can't be changed).
import { createEffect, createSignal, For, on, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc, type PlaylistInfo, type Track } from "../ipc";
import { filterByQuery } from "../lib/fuzzy";
import { coverUrl } from "../lib/images";
import { isAndroid } from "../lib/platform";
import { playlistTitle } from "../lib/playlistName";
import { addToPlaylist, createPlaylist, library } from "../stores/library";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const [picking, setPicking] = createSignal<Track[] | null>(null);

export function pickPlaylistFor(tracks: Track[]) {
  if (tracks.length > 0) setPicking(tracks);
}

/** Playlists songs can be added to: not the generated or smart ones. */
const editable = (p: PlaylistInfo) => !p.system && !p.smart;

export default function PlaylistPickerHost() {
  let dialog: HTMLDialogElement | undefined;
  const [query, setQuery] = createSignal("");
  const [has, setHas] = createSignal<Set<string>>(new Set());
  const [busy, setBusy] = createSignal(false);

  createEffect(
    on(picking, (tracks) => {
      setQuery("");
      setHas(new Set<string>());
      if (!tracks) return;
      ipc
        .libPlaylistsContaining(tracks.map((x) => x.video_id))
        .then((ids) => setHas(new Set(ids)))
        .catch(() => undefined);
    }),
  );

  const close = () => {
    dialog?.close();
    setPicking(null);
  };

  const choices = () => {
    const list = library.playlists.filter(editable);
    const q = query().trim();
    if (q) return filterByQuery(list, (p) => playlistTitle(p), q);
    // Pinned first, then the most recently changed (where songs go most).
    return [...list].sort(
      (a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at,
    );
  };

  const add = async (p: PlaylistInfo) => {
    const tracks = picking();
    if (!tracks || busy()) return;
    if (has().has(p.id)) {
      showToast(t("picker.already", { name: playlistTitle(p) }), "info");
      return;
    }
    setBusy(true);
    try {
      await addToPlaylist(p, tracks);
      close();
    } finally {
      setBusy(false);
    }
  };

  const create = async () => {
    const tracks = picking();
    if (!tracks || busy()) return;
    setBusy(true);
    try {
      const name = query().trim() || t("playlist.defaultName", { n: library.playlists.length + 1 });
      const info = await createPlaylist(name, tracks);
      showToast(t("playlist.added", { count: tracks.length, name: info.name }), "success");
      close();
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Show when={picking()}>
      {(tracks) => (
        // Escape is handled by the native `cancel` event; the click only catches the backdrop.
        // biome-ignore lint/a11y/useKeyWithClickEvents: see above
        <dialog
          ref={(el) => {
            dialog = el;
            queueMicrotask(() => el.showModal());
          }}
          data-ui="playlist-picker"
          aria-label={t("picker.title")}
          onCancel={(e) => {
            e.preventDefault();
            close();
          }}
          onClick={(e) => {
            // A click on the backdrop (outside the box) closes it.
            if (e.target === e.currentTarget) close();
          }}
        >
          <div data-ui="picker-head">
            <h2 data-ui="shelf-title">{t("picker.title")}</h2>
            <p data-ui="setting-hint">
              {tracks().length === 1
                ? tracks()[0]?.title
                : t("picker.songs", { n: tracks().length })}
            </p>
            <input
              data-ui="input"
              type="search"
              autofocus={!isAndroid}
              placeholder={t("picker.search")}
              aria-label={t("picker.search")}
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && choices()[0]) void add(choices()[0] as PlaylistInfo);
              }}
            />
          </div>
          <ul data-ui="picker-list">
            <li>
              <button
                type="button"
                data-ui="picker-row"
                disabled={busy()}
                onClick={() => void create()}
              >
                <span data-ui="picker-new" aria-hidden="true">
                  +
                </span>
                <span data-ui="picker-name">
                  {query().trim()
                    ? t("picker.createNamed", { name: query().trim() })
                    : t("playlist.new")}
                </span>
              </button>
            </li>
            <For each={choices()}>
              {(p) => (
                <li>
                  <button
                    type="button"
                    data-ui="picker-row"
                    data-has={has().has(p.id) || undefined}
                    disabled={busy()}
                    onClick={() => void add(p)}
                  >
                    <Dynamic
                      component={slot("CoverArt")}
                      url={coverUrl(p.cover_path) ?? p.thumb_url}
                      alt=""
                      size={40}
                    />
                    <span data-ui="picker-name">
                      {playlistTitle(p)}
                      <small>{t("page.songs", { count: p.track_count })}</small>
                    </span>
                    <Show when={has().has(p.id)}>
                      <span data-ui="picker-check" title={t("picker.alreadyHint")}>
                        ✓
                      </span>
                    </Show>
                  </button>
                </li>
              )}
            </For>
            <Show when={choices().length === 0 && query().trim()}>
              <li data-ui="setting-hint">{t("picker.none")}</li>
            </Show>
          </ul>
          <div data-ui="picker-foot">
            <Dynamic component={slot("Button")} variant="ghost" onClick={close}>
              {t("common.cancel")}
            </Dynamic>
          </div>
        </dialog>
      )}
    </Show>
  );
}
