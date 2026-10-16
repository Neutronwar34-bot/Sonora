// Playlists in the sidebar: create, open, drop tracks onto one, drag to reorder
// or into a folder, collapsible folders, and context menus (rename, duplicate,
// pin, move to a folder, delete).
import { A, useNavigate } from "@solidjs/router";
import { createSignal, For, Show } from "solid-js";
import { defaultPlaylistName, readDraggedTracks, TRACKS_MIME } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlaylistFolder, type PlaylistInfo } from "../ipc";
import { coverUrl } from "../lib/images";
import { isAndroid } from "../lib/platform";
import { addToPlaylist, createPlaylist, library } from "../stores/library";
import { settings } from "../stores/settings";
import {
  type MenuItem,
  openContextMenu,
  openPlaylistTool,
  openSmartEditor,
  showToast,
} from "../stores/ui";
import { Icon } from "./Icon";
import { originLabel } from "./LibrarySourceSwitch";

const PLAYLIST_MIME = "application/x-sonora-playlist";
const COLLAPSED_KEY = "sonora.collapsedFolders";

function loadCollapsed(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

const [collapsed, setCollapsed] = createSignal<ReadonlySet<string>>(loadCollapsed());

function toggleFolder(id: string) {
  const next = new Set(collapsed());
  if (next.has(id)) next.delete(id);
  else next.add(id);
  setCollapsed(next);
  try {
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
  } catch {
    // Remembering folds is a convenience only.
  }
}

async function newFolder(parent: string | null = null) {
  const name = window.prompt(t("folder.namePrompt"), t("folder.defaultName"));
  if (!name?.trim()) return;
  try {
    await ipc.libFolderCreate(name, parent);
  } catch {
    showToast(t("errors.saveFailed"), "error");
  }
}

function folderMenu(e: MouseEvent, f: PlaylistFolder) {
  openContextMenu(e, [
    {
      id: "rename",
      label: t("folder.rename"),
      run: async () => {
        const name = window.prompt(t("folder.namePrompt"), f.name);
        if (name?.trim() && name !== f.name) await ipc.libFolderRename(f.id, name);
      },
    },
    {
      id: "delete",
      label: t("folder.delete"),
      danger: true,
      run: async () => {
        if (!window.confirm(t("folder.confirmDelete", { name: f.name }))) return;
        await ipc.libFolderDelete(f.id);
      },
    },
  ]);
}

/** "Upload to YouTube Music / Spotify" entries for a playlist's menu. */
function uploads(p: PlaylistInfo): MenuItem[] {
  const accounts = settings.value?.accounts;
  if (!accounts || p.smart || p.system) return [];
  const connected = [
    ["ytm", accounts.ytm_user],
    ["spotify", accounts.spotify_user],
  ] as const;
  return connected
    .filter(([platform, user]) => user && !p.origins.includes(platform))
    .map(([platform]) => ({
      id: `upload:${platform}`,
      label: t("playlist.uploadTo", { platform: originLabel(platform) }),
      run: async () => {
        try {
          await ipc.libPlaylistUpload(p.id, platform);
          showToast(
            t("playlist.uploading", { name: p.name, platform: originLabel(platform) }),
            "success",
          );
        } catch {
          showToast(t("playlist.uploadFailed"), "error");
        }
      },
    }));
}

/** "Move to folder" entries for a playlist's menu. */
function folderMoves(p: PlaylistInfo): MenuItem[] {
  const moves: MenuItem[] = library.folders
    .filter((f) => f.id !== p.folder_id)
    .map((f) => ({
      id: `folder:${f.id}`,
      label: t("playlist.moveToFolder", { name: f.name }),
      run: () => void ipc.libPlaylistSetFolder(p.id, f.id),
    }));
  if (p.folder_id) {
    moves.push({
      id: "folder:none",
      label: t("playlist.removeFromFolder"),
      run: () => void ipc.libPlaylistSetFolder(p.id, null),
    });
  }
  return moves;
}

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
    ...folderMoves(p),
    ...uploads(p),
    ...(p.smart
      ? []
      : [
          {
            id: "duplicates",
            label: t("dupes.find"),
            run: () => openPlaylistTool({ kind: "duplicates", playlist: p }),
          },
        ]),
    {
      id: "merge",
      label: t("merge.menu"),
      run: () => openPlaylistTool({ kind: "merge", playlist: p }),
    },
    ...(["m3u8", "xspf", "csv", "json"] as const).map((format) => ({
      id: `export:${format}`,
      label: t("export.as", { format: format.toUpperCase() }),
      run: async () => {
        try {
          const path = await ipc.libPlaylistExport(p.id, format);
          if (path) showToast(t("export.done", { path }), "success");
        } catch {
          showToast(t("export.failed"), "error");
        }
      },
    })),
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

  const onDropOnPlaylist = (e: DragEvent, target: PlaylistInfo) => {
    e.preventDefault();
    e.stopPropagation();
    setOver(null);
    const moved = e.dataTransfer?.getData(PLAYLIST_MIME);
    if (moved) {
      if (moved === target.id) return;
      // Dropping on a playlist puts the dragged one right before it, in its folder.
      const list = library.playlists;
      const index = list.findIndex((x) => x.id === target.id);
      const prev = list[index - 1]?.id ?? null;
      void ipc
        .libPlaylistMove(moved, prev === moved ? null : prev, target.id)
        .then(() => ipc.libPlaylistSetFolder(moved, target.folder_id ?? null));
      return;
    }
    const tracks = readDraggedTracks(e);
    if (tracks?.length) void addToPlaylist(target, tracks);
  };

  const onDropOnFolder = (e: DragEvent, folder: PlaylistFolder) => {
    e.preventDefault();
    setOver(null);
    const moved = e.dataTransfer?.getData(PLAYLIST_MIME);
    if (moved) void ipc.libPlaylistSetFolder(moved, folder.id);
  };

  const accepts = (e: DragEvent, playlistsOnly: boolean) => {
    const types = e.dataTransfer?.types ?? [];
    return types.includes(PLAYLIST_MIME) || (!playlistsOnly && types.includes(TRACKS_MIME));
  };

  const PlaylistRow = (p: { list: PlaylistInfo }) => (
    <li
      data-drop-target={over() === p.list.id || undefined}
      onDragOver={(e) => {
        if (accepts(e, false)) {
          e.preventDefault();
          setOver(p.list.id);
        }
      }}
      onDragLeave={() => setOver((cur) => (cur === p.list.id ? null : cur))}
      onDrop={(e) => onDropOnPlaylist(e, p.list)}
    >
      <A
        href={`/playlist/${p.list.id}`}
        data-ui="sidebar-item"
        draggable={isAndroid ? undefined : "true"}
        onDragStart={(e) => {
          e.dataTransfer?.setData(PLAYLIST_MIME, p.list.id);
          if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          playlistMenu(e, p.list, navigate);
        }}
      >
        {/* Cover and "Playlist · N songs": hidden unless the theme lists
            the library with covers (Verde, like Spotify). */}
        <span data-ui="sidebar-cover" aria-hidden="true">
          <Show when={coverUrl(p.list.cover_path) ?? p.list.thumb_url}>
            {(src) => <img src={src()} alt="" loading="lazy" decoding="async" />}
          </Show>
        </span>
        <span data-ui="sidebar-text">
          <span data-ui="sidebar-name">{p.list.name}</span>
          <span data-ui="sidebar-meta">{t("sidebar.playlistMeta", { n: p.list.track_count })}</span>
        </span>
        <span data-ui="sidebar-count">{p.list.track_count}</span>
      </A>
    </li>
  );

  const FolderRow = (p: { folder: PlaylistFolder }) => {
    const open = () => !collapsed().has(p.folder.id);
    const inside = () => library.playlists.filter((x) => x.folder_id === p.folder.id);
    const subfolders = () => library.folders.filter((f) => f.parent_id === p.folder.id);
    return (
      <li data-ui="sidebar-folder" data-drop-target={over() === p.folder.id || undefined}>
        <button
          type="button"
          data-ui="sidebar-item"
          aria-expanded={open()}
          onClick={() => toggleFolder(p.folder.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            folderMenu(e, p.folder);
          }}
          onDragOver={(e) => {
            if (accepts(e, true)) {
              e.preventDefault();
              setOver(p.folder.id);
            }
          }}
          onDragLeave={() => setOver((cur) => (cur === p.folder.id ? null : cur))}
          onDrop={(e) => onDropOnFolder(e, p.folder)}
        >
          <span data-ui="folder-chevron" aria-hidden="true">
            {open() ? "▾" : "▸"}
          </span>
          <span data-ui="sidebar-name">{p.folder.name}</span>
          <span data-ui="sidebar-count">{inside().length}</span>
        </button>
        <Show when={open()}>
          <ul data-ui="sidebar-list">
            <For each={subfolders()}>{(f) => <FolderRow folder={f} />}</For>
            <For each={inside()}>{(pl) => <PlaylistRow list={pl} />}</For>
          </ul>
        </Show>
      </li>
    );
  };

  const addMenu = (e: MouseEvent) =>
    openContextMenu(e, [
      { id: "playlist", label: t("playlist.new"), run: () => void create() },
      { id: "smart", label: t("smart.new"), run: () => openSmartEditor() },
      { id: "folder", label: t("folder.new"), run: () => void newFolder() },
    ]);

  // Playlists whose folder no longer exists show at the top level.
  const known = () => new Set(library.folders.map((f) => f.id));
  const topFolders = () => library.folders.filter((f) => !f.parent_id || !known().has(f.parent_id));
  const loose = () => library.playlists.filter((p) => !p.folder_id || !known().has(p.folder_id));

  return (
    <section data-ui="sidebar-playlists" aria-label={t("nav.playlists")}>
      <div data-ui="sidebar-heading">
        <h2>{t("nav.playlists")}</h2>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("playlist.newMenu")}
          title={t("playlist.newMenu")}
          aria-haspopup="menu"
          onClick={(e) => addMenu(e)}
        >
          <Icon name="plus" />
        </button>
      </div>
      <ul data-ui="sidebar-list">
        <For each={topFolders()}>{(f) => <FolderRow folder={f} />}</For>
        <For each={loose()}>{(p) => <PlaylistRow list={p} />}</For>
      </ul>
    </section>
  );
}
