// Playlists in the sidebar: create, open, drop tracks onto one, drag to reorder,
// and a context menu (rename, duplicate, pin, delete).
import { A, useNavigate } from "@solidjs/router";
import { createSignal, For } from "solid-js";
import { defaultPlaylistName, readDraggedTracks, TRACKS_MIME } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlaylistInfo } from "../ipc";
import { addToPlaylist, createPlaylist, library } from "../stores/library";
import { openContextMenu, showToast } from "../stores/ui";
import { Icon } from "./Icon";

const PLAYLIST_MIME = "application/x-sonora-playlist";

export function playlistMenu(
  e: MouseEvent,
  p: PlaylistInfo,
  navigate: (href: string) => void,
  onRename?: () => void,
) {
  openContextMenu(e, [
    {
      id: "rename",
      label: t("playlist.edit"),
      run: () => (onRename ? onRename() : navigate(`/playlist/${p.id}?edit=1`)),
    },
    {
      id: "duplicate",
      label: t("playlist.duplicate"),
      run: async () => {
        const copy = await ipc.libPlaylistDuplicate(p.id, t("playlist.copyName", { name: p.name }));
        navigate(`/playlist/${copy.id}`);
      },
    },
    {
      id: "move-up",
      label: t("playlist.moveUp"),
      run: () => {
        const list = library.playlists;
        const i = list.findIndex((x) => x.id === p.id);
        if (i > 0) void ipc.libPlaylistMove(p.id, list[i - 2]?.id ?? null, list[i - 1]?.id ?? null);
      },
    },
    {
      id: "move-down",
      label: t("playlist.moveDown"),
      run: () => {
        const list = library.playlists;
        const i = list.findIndex((x) => x.id === p.id);
        if (i >= 0 && i < list.length - 1) {
          void ipc.libPlaylistMove(p.id, list[i + 1]?.id ?? null, list[i + 2]?.id ?? null);
        }
      },
    },
    {
      id: "pin",
      label: t(p.pinned ? "playlist.unpin" : "playlist.pin"),
      run: () => void ipc.libPlaylistSetPinned(p.id, !p.pinned),
    },
    {
      id: "delete",
      label: t("playlist.delete"),
      danger: true,
      run: async () => {
        if (!window.confirm(t("playlist.confirmDelete", { name: p.name }))) return;
        await ipc.libPlaylistDelete(p.id);
        showToast(t("playlist.deleted", { name: p.name }), "success");
        if (location.pathname === `/playlist/${p.id}`) navigate("/library");
      },
    },
  ]);
}

export default function SidebarPlaylists() {
  const navigate = useNavigate();
  const [over, setOver] = createSignal<string | null>(null);

  const create = async () => {
    const info = await createPlaylist(defaultPlaylistName());
    navigate(`/playlist/${info.id}?edit=1`);
  };

  const onDrop = (e: DragEvent, index: number) => {
    e.preventDefault();
    setOver(null);
    const target = library.playlists[index];
    if (!target) return;
    const moved = e.dataTransfer?.getData(PLAYLIST_MIME);
    if (moved) {
      if (moved === target.id) return;
      // Dropping on a playlist puts the dragged one right before it.
      const prev = library.playlists[index - 1]?.id ?? null;
      void ipc.libPlaylistMove(moved, prev === moved ? null : prev, target.id);
      return;
    }
    const tracks = readDraggedTracks(e);
    if (tracks?.length) void addToPlaylist(target, tracks);
  };

  return (
    <section data-ui="sidebar-playlists" aria-label={t("nav.playlists")}>
      <div data-ui="sidebar-heading">
        <h2>{t("nav.playlists")}</h2>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("playlist.new")}
          title={t("playlist.new")}
          onClick={() => void create()}
        >
          <Icon name="plus" />
        </button>
      </div>
      <ul data-ui="sidebar-list">
        <For each={library.playlists}>
          {(p, i) => (
            <li
              data-drop-target={over() === p.id || undefined}
              onDragOver={(e) => {
                const types = e.dataTransfer?.types ?? [];
                if (types.includes(TRACKS_MIME) || types.includes(PLAYLIST_MIME)) {
                  e.preventDefault();
                  setOver(p.id);
                }
              }}
              onDragLeave={() => setOver((cur) => (cur === p.id ? null : cur))}
              onDrop={(e) => onDrop(e, i())}
            >
              <A
                href={`/playlist/${p.id}`}
                data-ui="sidebar-item"
                draggable="true"
                onDragStart={(e) => {
                  e.dataTransfer?.setData(PLAYLIST_MIME, p.id);
                  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
                }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  playlistMenu(e, p, navigate);
                }}
              >
                <span data-ui="sidebar-name">{p.name}</span>
                <span data-ui="sidebar-count">{p.track_count}</span>
              </A>
            </li>
          )}
        </For>
      </ul>
    </section>
  );
}
