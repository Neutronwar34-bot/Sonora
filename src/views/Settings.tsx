// Settings: appearance, playback, downloads, storage, region, accounts,
// shortcuts and advanced. Every change applies immediately (no restart).
import { createResource, createSignal, For, type JSX, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import LibrarySourceSwitch, { originLabel } from "../components/LibrarySourceSwitch";
import RestoreLikesButton from "../components/RestoreLikesButton";
import SyncLikesButton from "../components/SyncLikesButton";
import { DEFAULT_SHORTCUTS, type ShortcutAction } from "../hooks/shortcuts";
import { type LanguagePref, locale, type MessageKey, t } from "../i18n";
import {
  type DiscordState,
  type DownloadFormat,
  events,
  ipc,
  type MirrorChanged,
  type Settings,
  type SettingsPatch,
  type StreamFormat,
  type UpdateInfo,
  type WeeklySource,
} from "../ipc";
import { isAndroid } from "../lib/platform";
import { deviceName, renameDevice } from "../stores/connect";
import { hidden, hideArtist, loadHidden, setHideExplicit } from "../stores/hidden";
import { onLibraryChanged } from "../stores/library";
import { settings, updateSettings } from "../stores/settings";
import { showToast } from "../stores/ui";
import { activeTheme, slot, THEMES } from "../themes/registry";

type Section = keyof Settings;

/** Replaces some fields of one section (sections are saved whole). */
function patch<S extends Section>(section: S, changes: Partial<Settings[S]>) {
  const current = settings.value?.[section];
  if (!current) return;
  void updateSettings({ [section]: { ...current, ...changes } } as SettingsPatch).catch(() =>
    showToast(t("errors.saveFailed"), "error"),
  );
}

function formatBytes(n: number): string {
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(0)} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}

function Row(p: { label: string; hint?: string; children: JSX.Element }) {
  return (
    <div data-ui="setting-row">
      <div data-ui="setting-text">
        <span data-ui="setting-label">{p.label}</span>
        <Show when={p.hint}>
          <span data-ui="setting-hint">{p.hint}</span>
        </Show>
      </div>
      <div data-ui="setting-control">{p.children}</div>
    </div>
  );
}

function Group(p: { id: string; title: string; children: JSX.Element }) {
  return (
    <section data-ui="settings-section" id={`settings-${p.id}`} aria-labelledby={`h-${p.id}`}>
      <h2 id={`h-${p.id}`} data-ui="section-title">
        {p.title}
      </h2>
      {p.children}
    </section>
  );
}

function Select<T extends string>(p: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
}) {
  return (
    <select
      data-ui="select"
      aria-label={p.label}
      value={p.value}
      onChange={(e) => p.onChange(e.currentTarget.value as T)}
    >
      <For each={p.options}>{(o) => <option value={o.value}>{o.label}</option>}</For>
    </select>
  );
}

function Check(p: {
  label: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <input
      type="checkbox"
      aria-label={p.label}
      checked={p.checked}
      disabled={p.disabled}
      onChange={(e) => p.onChange(e.currentTarget.checked)}
    />
  );
}

const COUNTRIES = [
  "AR",
  "BO",
  "BR",
  "CA",
  "CL",
  "CO",
  "CR",
  "DE",
  "EC",
  "ES",
  "FR",
  "GB",
  "GT",
  "IT",
  "JP",
  "MX",
  "PA",
  "PE",
  "PR",
  "PT",
  "PY",
  "US",
  "UY",
  "VE",
];
const CONTENT_LANGUAGES = ["es", "en", "pt", "fr", "de", "it", "ja"];

function ThemePicker(p: { active: string }) {
  const [themes] = createResource(async () =>
    Promise.all(Object.values(THEMES).map(async (mod) => (await mod.manifest()).default)),
  );
  const lang = () => locale();
  return (
    <fieldset data-ui="theme-picker">
      <legend class="visually-hidden">{t("settings.theme")}</legend>
      <For each={themes() ?? []}>
        {(th) => (
          <button
            type="button"
            aria-pressed={p.active === th.id}
            data-ui="theme-card"
            onClick={() => patch("appearance", { theme: th.id })}
          >
            <span
              data-ui="theme-preview"
              aria-hidden="true"
              style={{
                background: th.preview?.bg ?? "#888",
                color: th.preview?.fg ?? "#000",
              }}
            >
              <span data-ui="theme-preview-title">Aa</span>
              <span data-ui="theme-preview-accent" style={{ background: th.preview?.accent }} />
            </span>
            <span data-ui="theme-name">{th.name[lang()]}</span>
            <span data-ui="theme-tagline">{th.tagline[lang()]}</span>
          </button>
        )}
      </For>
    </fieldset>
  );
}

function Appearance(p: { s: Settings }) {
  return (
    <Group id="appearance" title={t("settings.section.appearance")}>
      <Row label={t("settings.language")}>
        <Select<LanguagePref>
          label={t("settings.language")}
          value={p.s.appearance.language}
          options={[
            { value: "system", label: t("settings.language.system") },
            { value: "es", label: t("settings.language.es") },
            { value: "en", label: t("settings.language.en") },
          ]}
          onChange={(language) => patch("appearance", { language })}
        />
      </Row>
      <Row label={t("settings.theme")} hint={t("settings.themeHint")}>
        <span />
      </Row>
      <ThemePicker active={p.s.appearance.theme} />
      <Show when={!isAndroid}>
        <Row label={t("settings.closeToTray")} hint={t("settings.closeToTrayHint")}>
          <Check
            label={t("settings.closeToTray")}
            checked={p.s.appearance.close_to_tray ?? true}
            onChange={(close_to_tray) => patch("appearance", { close_to_tray })}
          />
        </Row>
      </Show>
      <Row label={t("settings.reducedEffects")} hint={t("settings.reducedEffectsHint")}>
        <Check
          label={t("settings.reducedEffects")}
          checked={p.s.appearance.reduced_effects}
          onChange={(reduced_effects) => patch("appearance", { reduced_effects })}
        />
      </Row>
      <Show when={activeTheme()?.manifest.variants}>
        {(variants) => (
          <Row label={t("settings.themeVariant")}>
            <Select
              label={t("settings.themeVariant")}
              value={p.s.appearance.theme_variant ?? "auto"}
              options={[
                { value: "auto", label: t("settings.themeVariant.auto") },
                ...variants().map((v) => ({ value: v.id, label: v.name[locale()] })),
              ]}
              onChange={(v) => patch("appearance", { theme_variant: v === "auto" ? null : v })}
            />
          </Row>
        )}
      </Show>
    </Group>
  );
}

function Playback(p: { s: Settings }) {
  const [devices, { refetch }] = createResource(() => ipc.audioOutputDevices().catch(() => []));
  return (
    <Group id="playback" title={t("settings.section.playback")}>
      <Row label={t("settings.quality")} hint={t("settings.qualityHint")}>
        <Select
          label={t("settings.quality")}
          value={p.s.playback.quality}
          options={[
            { value: "auto", label: t("settings.quality.auto") },
            { value: "high", label: t("settings.quality.high") },
            { value: "saver", label: t("settings.quality.saver") },
          ]}
          onChange={(quality) => patch("playback", { quality })}
        />
      </Row>
      <Row label={t("settings.streamFormat")} hint={t("settings.streamFormatHint")}>
        <Select<StreamFormat>
          label={t("settings.streamFormat")}
          value={p.s.playback.stream_format ?? "aac"}
          options={[
            { value: "opus", label: t("settings.streamFormat.opus") },
            { value: "aac", label: t("settings.streamFormat.aac") },
          ]}
          onChange={(stream_format) => patch("playback", { stream_format })}
        />
      </Row>
      <Row label={t("settings.normalization")} hint={t("settings.normalizationHint")}>
        <Select
          label={t("settings.normalization")}
          value={p.s.playback.normalization}
          options={[
            { value: "off", label: t("settings.normalization.off") },
            { value: "track", label: t("settings.normalization.track") },
            { value: "album", label: t("settings.normalization.album") },
          ]}
          onChange={(normalization) => patch("playback", { normalization })}
        />
        <Show when={p.s.playback.normalization !== "off"}>
          <Select
            label={t("settings.normalizationTarget")}
            value={String(p.s.playback.normalization_target)}
            options={["-11", "-14", "-16", "-18", "-23"].map((v) => ({
              value: v,
              label: `${v} LUFS`,
            }))}
            onChange={(v) => patch("playback", { normalization_target: Number(v) })}
          />
        </Show>
      </Row>
      <Row label={t("settings.crossfade")} hint={t("settings.crossfadeHint")}>
        <input
          type="range"
          min={0}
          max={12}
          step={1}
          aria-label={t("settings.crossfade")}
          aria-valuetext={t("settings.seconds", { n: p.s.playback.crossfade_secs })}
          value={p.s.playback.crossfade_secs}
          onChange={(e) => patch("playback", { crossfade_secs: Number(e.currentTarget.value) })}
        />
        <span data-ui="unit">{t("settings.seconds", { n: p.s.playback.crossfade_secs })}</span>
      </Row>
      <Row label={t("private.session")} hint={t("private.hint")}>
        <Check
          label={t("private.session")}
          checked={p.s.playback.private_session ?? false}
          onChange={(private_session) => patch("playback", { private_session })}
        />
      </Row>
      <Row label={t("hidden.explicit")} hint={t("hidden.explicitHint")}>
        <Check
          label={t("hidden.explicit")}
          checked={hidden().explicit}
          onChange={(on) => void setHideExplicit(on)}
        />
      </Row>
      <Row label={t("hidden.title")} hint={t("hidden.hint")}>
        <Show
          when={hidden().tracks.length + hidden().artists.length > 0}
          fallback={<span data-ui="setting-hint">{t("hidden.none")}</span>}
        >
          <ul data-ui="hidden-list">
            <For each={hidden().artists}>
              {(name) => (
                <li>
                  <span>{t("hidden.artistItem", { name })}</span>
                  <button
                    type="button"
                    data-ui="link-button"
                    onClick={() => void hideArtist(name, false)}
                  >
                    {t("hidden.remove")}
                  </button>
                </li>
              )}
            </For>
            <For each={hidden().tracks}>
              {(tr) => (
                <li>
                  <span>
                    {tr.title} · {tr.artist}
                  </span>
                  <button
                    type="button"
                    data-ui="link-button"
                    onClick={() =>
                      void ipc
                        .libHideTrack(
                          {
                            video_id: tr.id,
                            title: tr.title,
                            artists: [],
                            album: null,
                            duration_ms: null,
                            thumbnail: null,
                            explicit: false,
                            kind: "song",
                            year: null,
                          },
                          false,
                        )
                        .then(() => loadHidden())
                    }
                  >
                    {t("hidden.remove")}
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </Row>
      <Row label={t("settings.autoplay")} hint={t("settings.autoplayHint")}>
        <Check
          label={t("settings.autoplay")}
          checked={p.s.playback.autoplay_radio}
          onChange={(autoplay_radio) => patch("playback", { autoplay_radio })}
        />
      </Row>
      <Row label={t("settings.preferAudio")} hint={t("settings.preferAudioHint")}>
        <Check
          label={t("settings.preferAudio")}
          checked={p.s.playback.prefer_audio_versions}
          onChange={(prefer_audio_versions) => patch("playback", { prefer_audio_versions })}
        />
      </Row>
      <Row label={t("settings.sponsorblock")} hint={t("settings.sponsorblockHint")}>
        <Check
          label={t("settings.sponsorblock")}
          checked={p.s.segments.sponsorblock}
          onChange={(sponsorblock) => patch("segments", { sponsorblock })}
        />
      </Row>
      <Row label={t("settings.skipNotice")}>
        <Check
          label={t("settings.skipNotice")}
          checked={p.s.segments.notify_on_skip}
          disabled={!p.s.segments.sponsorblock}
          onChange={(notify_on_skip) => patch("segments", { notify_on_skip })}
        />
      </Row>
      <Row label={t("settings.videoHeight")} hint={t("settings.videoHeightHint")}>
        <Select<string>
          label={t("settings.videoHeight")}
          value={String(p.s.playback.video_max_height ?? 720)}
          options={["360", "480", "720", "1080"].map((h) => ({ value: h, label: `${h}p` }))}
          onChange={(h) => patch("playback", { video_max_height: Number(h) })}
        />
      </Row>
      <Row label={t("settings.outputDevice")}>
        <select
          data-ui="select"
          aria-label={t("settings.outputDevice")}
          value={p.s.playback.output_device ?? ""}
          onFocus={() => void refetch()}
          onChange={(e) => patch("playback", { output_device: e.currentTarget.value || null })}
        >
          <option value="">{t("settings.outputDevice.default")}</option>
          <For each={devices() ?? []}>{(d) => <option value={d.id}>{d.name}</option>}</For>
        </select>
      </Row>
    </Group>
  );
}

function Downloads(p: { s: Settings }) {
  const [folder, { refetch }] = createResource(() => ipc.dlFolder().catch(() => null));
  const [ffmpeg, ffmpegCtl] = createResource(() => ipc.dlFfmpegStatus().catch(() => null));
  const [installing, setInstalling] = createSignal(false);
  const formatHint = () => {
    if (installing()) return t("settings.ffmpegInstalling");
    return {
      m4a: t("settings.dlFormat.m4a"),
      opus: t("settings.dlFormat.opus"),
      mp3: t("settings.dlFormat.mp3"),
    }[p.s.downloads.format];
  };
  /** MP3 needs ffmpeg: offer to download it first (with its size). */
  const chooseFormat = async (format: DownloadFormat) => {
    if (format !== "mp3" || ffmpeg()?.available) {
      patch("downloads", { format });
      return;
    }
    const st = ffmpeg();
    if (!st?.can_install) {
      showToast(t("settings.ffmpegSystem"), "error");
      return;
    }
    if (!window.confirm(t("settings.ffmpegConfirm", { mb: st.download_mb }))) return;
    setInstalling(true);
    try {
      await ipc.dlFfmpegInstall();
      showToast(t("settings.ffmpegInstalled"), "success");
      patch("downloads", { format });
    } catch {
      showToast(t("settings.ffmpegFailed"), "error");
    } finally {
      setInstalling(false);
      void ffmpegCtl.refetch();
    }
  };
  const choose = async () => {
    const picked = await ipc.pickFolder();
    if (picked) {
      patch("downloads", { folder: picked });
      setTimeout(() => void refetch(), 300);
    }
  };
  return (
    <Group id="downloads" title={t("settings.section.downloads")}>
      <Row label={t("settings.downloadFolder")} hint={folder() ?? ""}>
        <Dynamic component={slot("Button")} onClick={() => void choose()}>
          {t("settings.chooseFolder")}
        </Dynamic>
        <Show when={p.s.downloads.folder}>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            onClick={() => {
              patch("downloads", { folder: null });
              setTimeout(() => void refetch(), 300);
            }}
          >
            {t("settings.defaultFolder")}
          </Dynamic>
        </Show>
      </Row>
      <Row label={t("settings.concurrent")}>
        <input
          data-ui="input"
          type="number"
          min={1}
          max={6}
          aria-label={t("settings.concurrent")}
          value={p.s.downloads.concurrent}
          onChange={(e) => {
            const n = Math.min(6, Math.max(1, Number(e.currentTarget.value) || 3));
            patch("downloads", { concurrent: n });
          }}
        />
      </Row>
      <Row label={t("settings.dlFormat")} hint={formatHint()}>
        <Select<DownloadFormat>
          label={t("settings.dlFormat")}
          value={p.s.downloads.format}
          options={[
            { value: "m4a", label: "M4A (AAC)" },
            { value: "opus", label: "Opus" },
            { value: "mp3", label: "MP3" },
          ]}
          onChange={(format) => void chooseFormat(format)}
        />
      </Row>
      <Row label={t("settings.embedCover")}>
        <Check
          label={t("settings.embedCover")}
          checked={p.s.downloads.embed_cover}
          onChange={(embed_cover) => patch("downloads", { embed_cover })}
        />
      </Row>
      <Row label={t("settings.embedLyrics")}>
        <Check
          label={t("settings.embedLyrics")}
          checked={p.s.downloads.embed_lyrics}
          onChange={(embed_lyrics) => patch("downloads", { embed_lyrics })}
        />
      </Row>
      <Row label={t("settings.saveLrc")} hint={t("settings.saveLrcHint")}>
        <Check
          label={t("settings.saveLrc")}
          checked={p.s.downloads.save_lrc}
          onChange={(save_lrc) => patch("downloads", { save_lrc })}
        />
      </Row>
    </Group>
  );
}

function Storage(p: { s: Settings }) {
  const [usage, { refetch }] = createResource(() => ipc.cacheUsage().catch(() => null));
  const clear = async (kind: "audio" | "images") => {
    await ipc.cacheClear(kind);
    showToast(t("settings.cacheCleared"), "success");
    void refetch();
  };
  const limit = (key: "audio_cache_limit_mb" | "image_cache_limit_mb", label: string) => (
    <input
      data-ui="input"
      type="number"
      min={0}
      step={128}
      aria-label={label}
      value={p.s.storage[key]}
      onChange={(e) =>
        patch("storage", { [key]: Math.max(0, Math.round(Number(e.currentTarget.value) || 0)) })
      }
    />
  );
  const parts = () => {
    const u = usage();
    if (!u) return [];
    return [
      { key: "downloads", label: t("storage.downloads"), bytes: u.download_bytes },
      { key: "audio", label: t("storage.audio"), bytes: u.audio_bytes },
      { key: "images", label: t("storage.images"), bytes: u.image_bytes },
      { key: "database", label: t("storage.database"), bytes: u.database_bytes },
      { key: "other", label: t("storage.other"), bytes: u.other_bytes + u.log_bytes },
    ];
  };
  const total = () => parts().reduce((n, x) => n + x.bytes, 0);
  return (
    <Group id="storage" title={t("settings.section.storage")}>
      <Show when={usage()}>
        <div data-ui="storage-usage">
          <p data-ui="setting-label">{t("storage.total", { size: formatBytes(total()) })}</p>
          <div data-ui="storage-bar" role="img" aria-label={t("storage.barLabel")}>
            <For each={parts()}>
              {(x) => (
                <span
                  data-part={x.key}
                  style={{ width: `${total() ? (x.bytes / total()) * 100 : 0}%` }}
                  title={`${x.label}: ${formatBytes(x.bytes)}`}
                />
              )}
            </For>
          </div>
          <ul data-ui="storage-legend">
            <For each={parts()}>
              {(x) => (
                <li>
                  <span data-part={x.key} aria-hidden="true" />
                  {x.label} · {formatBytes(x.bytes)}
                </li>
              )}
            </For>
          </ul>
        </div>
      </Show>
      <Row
        label={t("storage.downloads")}
        hint={t("storage.downloadFiles", { count: usage()?.download_files ?? 0 })}
      >
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          onClick={() => void ipc.openDownloadsFolder().catch(() => undefined)}
        >
          {t("storage.openFolder")}
        </Dynamic>
      </Row>
      <Row
        label={t("settings.audioCache")}
        hint={t("settings.cacheUsage", { size: formatBytes(usage()?.audio_bytes ?? 0) })}
      >
        {limit("audio_cache_limit_mb", t("settings.audioCache"))}
        <span data-ui="unit">MB</span>
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => void clear("audio")}>
          {t("settings.clear")}
        </Dynamic>
      </Row>
      <Row
        label={t("settings.imageCache")}
        hint={t("settings.cacheUsage", { size: formatBytes(usage()?.image_bytes ?? 0) })}
      >
        {limit("image_cache_limit_mb", t("settings.imageCache"))}
        <span data-ui="unit">MB</span>
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => void clear("images")}>
          {t("settings.clear")}
        </Dynamic>
      </Row>
      <Row label={t("downloads.offlineMode")} hint={t("settings.offlineHint")}>
        <Check
          label={t("downloads.offlineMode")}
          checked={p.s.storage.offline_mode}
          onChange={(offline_mode) => patch("storage", { offline_mode })}
        />
      </Row>
    </Group>
  );
}

function Region(p: { s: Settings }) {
  // A function, not a constant: the label must follow language changes.
  const auto = () => t("settings.auto");
  return (
    <Group id="region" title={t("settings.section.region")}>
      <Row label={t("settings.country")} hint={t("settings.countryHint")}>
        <Select
          label={t("settings.country")}
          value={p.s.region.country ?? ""}
          options={[
            { value: "", label: auto() },
            ...COUNTRIES.map((c) => ({ value: c, label: c })),
          ]}
          onChange={(c) => patch("region", { country: c || null })}
        />
      </Row>
      <Row label={t("settings.contentLanguage")}>
        <Select
          label={t("settings.contentLanguage")}
          value={p.s.region.content_language ?? ""}
          options={[
            { value: "", label: auto() },
            ...CONTENT_LANGUAGES.map((l) => ({ value: l, label: l })),
          ]}
          onChange={(l) => patch("region", { content_language: l || null })}
        />
      </Row>
    </Group>
  );
}

const SHORTCUT_LABELS: Record<ShortcutAction, MessageKey> = {
  toggle: "shortcut.toggle",
  next: "shortcut.next",
  previous: "shortcut.previous",
  seekForward: "shortcut.seekForward",
  seekBackward: "shortcut.seekBackward",
  volumeUp: "shortcut.volumeUp",
  volumeDown: "shortcut.volumeDown",
  mute: "shortcut.mute",
  like: "shortcut.like",
  shuffle: "shortcut.shuffle",
  repeat: "shortcut.repeat",
  search: "shortcut.search",
  searchSlash: "shortcut.searchAlt",
  queue: "shortcut.queue",
  lyrics: "shortcut.lyrics",
  palette: "shortcut.palette",
  nowPlaying: "shortcut.nowPlaying",
  back: "shortcut.back",
  forward: "shortcut.forward",
  settings: "shortcut.settings",
};

function Shortcuts(p: { s: Settings }) {
  const set = (action: string, value: string) => {
    const overrides = { ...p.s.shortcuts.overrides };
    if (value === DEFAULT_SHORTCUTS[action as ShortcutAction]) delete overrides[action];
    else overrides[action] = value;
    patch("shortcuts", { overrides });
  };
  return (
    <Group id="shortcuts" title={t("settings.section.shortcuts")}>
      <Row label={t("settings.globalShortcuts")} hint={t("settings.globalShortcutsHint")}>
        <Check
          label={t("settings.globalShortcuts")}
          checked={p.s.shortcuts.global_enabled}
          onChange={(global_enabled) => patch("shortcuts", { global_enabled })}
        />
      </Row>
      <table data-ui="shortcut-table">
        <tbody>
          <For each={Object.keys(DEFAULT_SHORTCUTS) as ShortcutAction[]}>
            {(action) => (
              <tr>
                <th scope="row">{t(SHORTCUT_LABELS[action])}</th>
                <td>
                  <input
                    data-ui="input"
                    aria-label={t(SHORTCUT_LABELS[action])}
                    value={p.s.shortcuts.overrides[action] ?? DEFAULT_SHORTCUTS[action]}
                    placeholder={t("settings.shortcutDisabled")}
                    onChange={(e) => set(action, e.currentTarget.value.trim())}
                  />
                </td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </Group>
  );
}

function Backup() {
  const [busy, setBusy] = createSignal(false);
  const [confirming, setConfirming] = createSignal(false);
  const create = async () => {
    setBusy(true);
    try {
      const m = await ipc.backupCreate();
      if (m)
        showToast(t("backup.created", { tracks: m.tracks, playlists: m.playlists }), "success");
    } catch {
      showToast(t("backup.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  const restore = async () => {
    setConfirming(false);
    setBusy(true);
    try {
      const m = await ipc.backupRestore();
      if (m) {
        showToast(t("backup.restoring", { tracks: m.tracks }), "success");
        // The staged database replaces the live one while starting again.
        setTimeout(() => void ipc.appRestart(), 1200);
      }
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("backup.invalid")} (${detail})` : t("backup.invalid"), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Row label={t("backup.title")} hint={t("backup.hint")}>
        <div data-ui="account-form">
          <Dynamic component={slot("Button")} disabled={busy()} onClick={() => void create()}>
            {t("backup.create")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => setConfirming(true)}
          >
            {t("backup.restore")}
          </Dynamic>
        </div>
      </Row>
      <Dynamic
        component={slot("Dialog")}
        open={confirming()}
        title={t("backup.restore")}
        onClose={() => setConfirming(false)}
      >
        <p>{t("backup.confirm")}</p>
        <div data-ui="dialog-actions">
          <Dynamic component={slot("Button")} variant="ghost" onClick={() => setConfirming(false)}>
            {t("common.cancel")}
          </Dynamic>
          <Dynamic component={slot("Button")} variant="danger" onClick={() => void restore()}>
            {t("backup.chooseFile")}
          </Dynamic>
        </div>
      </Dynamic>
    </>
  );
}

function Updates() {
  const [url, setUrl] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [found, setFound] = createSignal<UpdateInfo | null>(null);
  const [defaultUrl, setDefaultUrl] = createSignal("");
  onMount(() => {
    void ipc
      .updateDefaultUrl()
      .then(setDefaultUrl)
      .catch(() => undefined);
    void ipc
      .appFlagGet("update_url")
      .then((v) => setUrl(v ?? ""))
      .catch(() => undefined);
  });
  const check = async () => {
    const address = url().trim();
    setBusy(true);
    setFound(null);
    try {
      await ipc.appFlagSet("update_url", address);
      const info = await ipc.updateCheck(address);
      if (info) setFound(info);
      else showToast(t("update.upToDate"), "success");
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("update.failed")} (${detail})` : t("update.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  const install = async () => {
    setBusy(true);
    try {
      showToast(t("update.installing"), "info");
      await ipc.updateInstall(url().trim());
    } catch {
      showToast(t("update.failed"), "error");
      setBusy(false);
    }
  };
  return (
    <Row label={t("update.title")} hint={t("update.hint")}>
      <div data-ui="account-form">
        <input
          data-ui="input"
          type="url"
          spellcheck={false}
          autocomplete="off"
          aria-label={t("update.url")}
          placeholder={defaultUrl()}
          value={url()}
          onInput={(e) => setUrl(e.currentTarget.value)}
        />
        <Dynamic
          component={slot("Button")}
          disabled={busy() || (url().trim() !== "" && !url().trim().startsWith("https://"))}
          onClick={() => void check()}
        >
          {t("update.check")}
        </Dynamic>
        <Show when={found()}>
          {(f) => (
            <>
              <p data-ui="setting-hint" role="status">
                {t("update.available", { version: f().version })}
              </p>
              <Dynamic
                component={slot("Button")}
                variant="primary"
                disabled={busy()}
                onClick={() => void install()}
              >
                {t("update.install")}
              </Dynamic>
            </>
          )}
        </Show>
      </div>
    </Row>
  );
}

function Advanced() {
  const [diag, { refetch }] = createResource(() => ipc.diagnostics().catch(() => null));
  const [updating, setUpdating] = createSignal(false);
  const update = async () => {
    setUpdating(true);
    try {
      await ipc.toolsUpdate();
      showToast(t("settings.ytdlpUpdated"), "success");
    } catch {
      showToast(t("settings.ytdlpUpdateFailed"), "error");
    } finally {
      setUpdating(false);
      void refetch();
    }
  };
  const ytdlp = () => diag()?.tools.yt_dlp;
  return (
    <Group id="advanced" title={t("settings.section.advanced")}>
      <Row
        label="yt-dlp"
        hint={
          ytdlp()?.installed
            ? t("settings.ytdlpVersion", { version: ytdlp()?.version ?? "?" })
            : t("settings.ytdlpMissing")
        }
      >
        <Dynamic component={slot("Button")} disabled={updating()} onClick={() => void update()}>
          {t(ytdlp()?.installed ? "settings.update" : "settings.install")}
        </Dynamic>
      </Row>
      <Backup />
      <Show when={!isAndroid}>
        <Updates />
      </Show>
      <Row label={t("settings.diagnostics")} hint={`Sonora ${diag()?.version ?? ""}`}>
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => void refetch()}>
          {t("settings.refresh")}
        </Dynamic>
      </Row>
      <Show when={diag()}>
        {(d) => (
          <table data-ui="diagnostics-table">
            <thead>
              <tr>
                <th scope="col">{t("settings.diag.route")}</th>
                <th scope="col">{t("settings.diag.avg")}</th>
                <th scope="col">{t("settings.diag.ok")}</th>
                <th scope="col">{t("settings.diag.failed")}</th>
              </tr>
            </thead>
            <tbody>
              <Show when={d().startup_ms != null}>
                <tr>
                  <th scope="row">{t("settings.diag.startup")}</th>
                  <td>{d().startup_ms} ms</td>
                  <td />
                  <td />
                </tr>
              </Show>
              <For each={d().routes}>
                {(r) => (
                  <tr data-skipped={r.skipped || undefined}>
                    <th scope="row">{r.route}</th>
                    <td>{r.avg_ms != null ? `${Math.round(r.avg_ms)} ms` : "–"}</td>
                    <td>{r.successes}</td>
                    <td>{r.failures}</td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        )}
      </Show>
    </Group>
  );
}

function LibraryFolders(p: { s: Settings }) {
  const [status, { refetch }] = createResource(() => ipc.localScanStatus().catch(() => null));
  // While a scan runs, check again every couple of seconds; a finished scan
  // that changed something announces itself with a `local` library event.
  const timer = setInterval(() => {
    if (status()?.scanning) void refetch();
  }, 2000);
  onCleanup(() => clearInterval(timer));
  onCleanup(
    onLibraryChanged((e) => {
      if (e.scope === "local") void refetch();
    }),
  );
  const folders = () => p.s.library.local_folders;
  const add = async () => {
    const picked = await ipc.pickFolder();
    if (picked && !folders().includes(picked)) {
      patch("library", { local_folders: [...folders(), picked] });
      // The scan starts after a 2 s quiet period.
      setTimeout(() => void refetch(), 3000);
    }
  };
  const summary = () => {
    const st = status();
    if (st?.scanning) return t("settings.localScanning");
    const r = st?.last;
    return r ? t("settings.localSummary", { files: r.files, failed: r.failed }) : "";
  };
  return (
    <Group id="library" title={t("settings.section.library")}>
      <Row label={t("settings.notifyReleases")} hint={t("settings.notifyReleasesHint")}>
        <Check
          label={t("settings.notifyReleases")}
          checked={p.s.library.notify_releases ?? true}
          onChange={(notify_releases) => patch("library", { notify_releases })}
        />
      </Row>
      <Row label={t("settings.localFolders")} hint={t("settings.localFoldersHint")}>
        <div data-ui="account-form">
          <For each={folders()}>
            {(f) => (
              <div data-ui="folder-row">
                <span data-ui="folder-path" title={f}>
                  {f}
                </span>
                <button
                  type="button"
                  data-ui="icon-button"
                  aria-label={t("settings.localRemove", { folder: f })}
                  title={t("settings.localRemove", { folder: f })}
                  onClick={() =>
                    patch("library", { local_folders: folders().filter((x) => x !== f) })
                  }
                >
                  ✕
                </button>
              </div>
            )}
          </For>
          <Dynamic component={slot("Button")} onClick={() => void add()}>
            {t("settings.localAdd")}
          </Dynamic>
        </div>
      </Row>
      <Show when={folders().length > 0}>
        <Row label={t("settings.localRescan")} hint={summary()}>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={status()?.scanning ?? false}
            onClick={() => {
              void ipc.localRescan();
              setTimeout(() => void refetch(), 300);
            }}
          >
            {t("settings.localRescan")}
          </Dynamic>
        </Row>
      </Show>
    </Group>
  );
}

function YouTubeMusic(p: { s: Settings }) {
  const [busy, setBusy] = createSignal(false);
  const [pasting, setPasting] = createSignal(false);
  const [cookies, setCookies] = createSignal("");
  const run = async (step: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await step();
    } catch {
      showToast(t("ytm.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  const signedIn = (name: string) =>
    showToast(t("accounts.connectedAs", { user: name }), "success");
  const [expired, { refetch: refetchExpired }] = createResource(() =>
    ipc.ytmSessionExpired().catch(() => false),
  );
  return (
    <Show
      when={p.s.accounts.ytm_user}
      fallback={
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("ytm.help")}</p>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy()}
            onClick={() => void run(async () => signedIn(await ipc.ytmSignInWindow()))}
          >
            {t("ytm.signInWindow")}
          </Dynamic>
          <Show
            when={pasting()}
            fallback={
              <Dynamic component={slot("Button")} variant="ghost" onClick={() => setPasting(true)}>
                {t("ytm.pasteCookies")}
              </Dynamic>
            }
          >
            <ol data-ui="setting-hint">
              <li>{t("ytm.step1")}</li>
              <li>{t("ytm.step2")}</li>
              <li>{t("ytm.step3")}</li>
            </ol>
            <textarea
              data-ui="input"
              rows={4}
              spellcheck={false}
              aria-label={t("ytm.cookiesLabel")}
              placeholder="cookie: …"
              value={cookies()}
              onInput={(e) => setCookies(e.currentTarget.value)}
            />
            <Dynamic
              component={slot("Button")}
              disabled={busy() || !cookies().trim()}
              onClick={() =>
                void run(async () => {
                  signedIn(await ipc.ytmSignInCookies(cookies()));
                  setCookies("");
                  setPasting(false);
                })
              }
            >
              {t("accounts.connect")}
            </Dynamic>
          </Show>
        </div>
      }
    >
      {(user) => (
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("accounts.connectedAs", { user: user() })}</p>
          <Show when={expired()}>
            <p data-ui="setting-hint" role="alert">
              {t("ytm.expired")}
            </p>
            <Dynamic
              component={slot("Button")}
              variant="primary"
              disabled={busy()}
              onClick={() =>
                void run(async () => {
                  signedIn(await ipc.ytmSignInWindow());
                  refetchExpired();
                })
              }
            >
              {t("ytm.reconnect")}
            </Dynamic>
          </Show>
          <Dynamic
            component={slot("Button")}
            disabled={busy()}
            onClick={() =>
              void run(async () => {
                const r = await ipc.ytmSyncLibrary();
                showToast(
                  t("ytm.synced", {
                    likes: r.likes_added,
                    playlists: r.playlists_imported,
                    tracks: r.tracks_added,
                  }),
                  "success",
                );
              })
            }
          >
            {t("ytm.syncNow")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => void run(() => ipc.ytmSignOut())}
          >
            {t("ytm.signOut")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}

function Spotify(p: { s: Settings }) {
  const [busy, setBusy] = createSignal(false);
  const [clientId, setClientId] = createSignal(p.s.accounts.spotify_client_id ?? "");
  const run = async (step: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await step();
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("spotify.failed")} (${detail})` : t("spotify.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  const connect = () =>
    run(async () => {
      patch("accounts", { spotify_client_id: clientId().trim() });
      const name = await ipc.spotifySignIn();
      showToast(t("accounts.connectedAs", { user: name }), "success");
    });
  return (
    <Show
      when={p.s.accounts.spotify_user}
      fallback={
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("spotify.webHint")}</p>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy()}
            onClick={() =>
              void run(async () => {
                const name = await ipc.spotifyWebSignIn();
                showToast(t("accounts.connectedAs", { user: name }), "success");
              })
            }
          >
            {busy() ? t("spotify.webWaiting") : t("spotify.webConnect")}
          </Dynamic>
          <details data-ui="setting-details">
            <summary>{t("spotify.apiAlternative")}</summary>
            <ol data-ui="setting-hint">
              <li>{t("spotify.step1")}</li>
              <li>{t("spotify.step2", { uri: "http://127.0.0.1:43210/callback" })}</li>
              <li>{t("spotify.step3")}</li>
            </ol>
            <p data-ui="setting-hint">{t("spotify.premium")}</p>
            <input
              data-ui="input"
              type="text"
              spellcheck={false}
              autocomplete="off"
              aria-label={t("spotify.clientId")}
              placeholder={t("spotify.clientId")}
              value={clientId()}
              onInput={(e) => setClientId(e.currentTarget.value)}
            />
            <Dynamic
              component={slot("Button")}
              disabled={busy() || !clientId().trim()}
              onClick={() => void connect()}
            >
              {busy() ? t("spotify.waiting") : t("accounts.connect")}
            </Dynamic>
          </details>
        </div>
      }
    >
      {(user) => (
        <div data-ui="account-form">
          <p data-ui="setting-hint">
            {t("accounts.connectedAs", { user: user() })}
            {p.s.accounts.spotify_web ? ` · ${t("spotify.viaWeb")}` : ""}
          </p>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => void run(() => ipc.spotifySignOut())}
          >
            {t("spotify.signOut")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}

function YouTubeApi(p: { s: Settings }) {
  const [busy, setBusy] = createSignal(false);
  const [clientId, setClientId] = createSignal(p.s.accounts.youtube_client_id ?? "");
  const [secret, setSecret] = createSignal("");
  const run = async (step: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await step();
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("youtubeApi.failed")} (${detail})` : t("youtubeApi.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Show
      when={p.s.accounts.youtube_connected}
      fallback={
        <div data-ui="account-form">
          <ol data-ui="setting-hint">
            <li>{t("youtubeApi.step1")}</li>
            <li>{t("youtubeApi.step2")}</li>
            <li>{t("youtubeApi.step3")}</li>
          </ol>
          <p data-ui="setting-hint">{t("youtubeApi.quota")}</p>
          <input
            data-ui="input"
            type="text"
            spellcheck={false}
            autocomplete="off"
            aria-label={t("youtubeApi.clientId")}
            placeholder={t("youtubeApi.clientId")}
            value={clientId()}
            onInput={(e) => setClientId(e.currentTarget.value)}
          />
          <input
            data-ui="input"
            type="password"
            autocomplete="off"
            aria-label={t("youtubeApi.secret")}
            placeholder={t("youtubeApi.secret")}
            value={secret()}
            onInput={(e) => setSecret(e.currentTarget.value)}
          />
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy() || !clientId().trim() || !secret().trim()}
            onClick={() =>
              void run(async () => {
                await ipc.youtubeApiSignIn(clientId(), secret());
                setSecret("");
                showToast(t("youtubeApi.connected"), "success");
              })
            }
          >
            {busy() ? t("spotify.waiting") : t("accounts.connect")}
          </Dynamic>
        </div>
      }
    >
      <div data-ui="account-form">
        <p data-ui="setting-hint">{t("youtubeApi.connected")}</p>
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          disabled={busy()}
          onClick={() => void run(() => ipc.youtubeApiSignOut())}
        >
          {t("youtubeApi.signOut")}
        </Dynamic>
      </div>
    </Show>
  );
}

function LastFm(p: { s: Settings; pending: number; onChange: () => void }) {
  const [key, setKey] = createSignal(p.s.accounts.lastfm_api_key);
  const [secret, setSecret] = createSignal("");
  const [waiting, setWaiting] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const run = async (step: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      await step();
      if (ok) showToast(ok, "success");
    } catch {
      showToast(t("accounts.failed"), "error");
    } finally {
      setBusy(false);
      p.onChange();
    }
  };
  return (
    <Show
      when={p.s.accounts.lastfm_user}
      fallback={
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("accounts.lastfmHelp")}</p>
          <input
            data-ui="input"
            type="text"
            autocomplete="off"
            spellcheck={false}
            aria-label={t("accounts.apiKey")}
            placeholder={t("accounts.apiKey")}
            value={key()}
            onInput={(e) => setKey(e.currentTarget.value)}
          />
          <input
            data-ui="input"
            type="password"
            autocomplete="off"
            aria-label={t("accounts.apiSecret")}
            placeholder={t("accounts.apiSecret")}
            value={secret()}
            onInput={(e) => setSecret(e.currentTarget.value)}
          />
          <Show
            when={waiting()}
            fallback={
              <Dynamic
                component={slot("Button")}
                disabled={busy() || !key().trim() || !secret().trim()}
                onClick={() =>
                  void run(async () => {
                    await ipc.scrobbleLastfmBegin(key(), secret());
                    setWaiting(true);
                  })
                }
              >
                {t("accounts.connect")}
              </Dynamic>
            }
          >
            <p data-ui="setting-hint">{t("accounts.lastfmApprove")}</p>
            <Dynamic
              component={slot("Button")}
              variant="primary"
              disabled={busy()}
              onClick={() =>
                void run(async () => {
                  await ipc.scrobbleLastfmFinish();
                  setWaiting(false);
                  setSecret("");
                }, t("accounts.connected"))
              }
            >
              {t("accounts.finish")}
            </Dynamic>
          </Show>
        </div>
      }
    >
      {(user) => (
        <div data-ui="account-form">
          <p data-ui="setting-hint">
            {t("accounts.connectedAs", { user: user() })}
            <Show when={p.pending > 0}> · {t("accounts.pending", { n: p.pending })}</Show>
          </p>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => void run(() => ipc.scrobbleDisconnect("lastfm"))}
          >
            {t("accounts.disconnect")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}

function ListenBrainz(p: { s: Settings; pending: number; onChange: () => void }) {
  const [token, setToken] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const run = async (step: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      await step();
      if (ok) showToast(ok, "success");
    } catch {
      showToast(t("accounts.failed"), "error");
    } finally {
      setBusy(false);
      p.onChange();
    }
  };
  return (
    <Show
      when={p.s.accounts.listenbrainz_user}
      fallback={
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("accounts.listenbrainzHelp")}</p>
          <input
            data-ui="input"
            type="password"
            autocomplete="off"
            aria-label={t("accounts.token")}
            placeholder={t("accounts.token")}
            value={token()}
            onInput={(e) => setToken(e.currentTarget.value)}
          />
          <Dynamic
            component={slot("Button")}
            disabled={busy() || !token().trim()}
            onClick={() =>
              void run(async () => {
                await ipc.scrobbleListenbrainzConnect(token());
                setToken("");
              }, t("accounts.connected"))
            }
          >
            {t("accounts.connect")}
          </Dynamic>
        </div>
      }
    >
      {(user) => (
        <div data-ui="account-form">
          <p data-ui="setting-hint">
            {t("accounts.connectedAs", { user: user() })}
            <Show when={p.pending > 0}> · {t("accounts.pending", { n: p.pending })}</Show>
          </p>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => void run(() => ipc.scrobbleDisconnect("listenbrainz"))}
          >
            {t("accounts.disconnect")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}

const DISCORD_ID = /^\d{15,21}$/;

function Discord(p: { s: Settings }) {
  const [appId, setAppId] = createSignal(p.s.accounts.discord_app_id ?? "");
  const [status, setStatus] = createSignal<DiscordState>("off");
  const poll = () =>
    void ipc
      .discordStatus()
      .then(setStatus)
      .catch(() => setStatus("off"));
  onMount(poll);
  // The connection changes when Discord opens or closes: check every few seconds.
  const timer = setInterval(poll, 4000);
  onCleanup(() => clearInterval(timer));
  const valid = () => DISCORD_ID.test(appId().trim());
  const saved = () => (p.s.accounts.discord_app_id ?? "") === appId().trim();
  return (
    <div data-ui="account-form">
      <ol data-ui="setting-hint">
        <li>{t("discord.step1")}</li>
        <li>{t("discord.step2")}</li>
        <li>{t("discord.step3")}</li>
      </ol>
      <input
        data-ui="input"
        type="text"
        inputMode="numeric"
        spellcheck={false}
        autocomplete="off"
        aria-label={t("discord.appId")}
        placeholder={t("discord.appId")}
        value={appId()}
        onInput={(e) => setAppId(e.currentTarget.value)}
      />
      <Dynamic
        component={slot("Button")}
        disabled={saved() || (appId().trim() !== "" && !valid())}
        onClick={() => patch("accounts", { discord_app_id: appId().trim() })}
      >
        {t("common.save")}
      </Dynamic>
      <Show when={appId().trim() !== "" && !valid()}>
        <p data-ui="setting-hint" role="alert">
          {t("discord.invalidId")}
        </p>
      </Show>
      <p data-ui="setting-hint" role="status">
        {t(`discord.status.${status()}`)}
      </p>
    </div>
  );
}

function AcoustId(p: { s: Settings }) {
  const [key, setKey] = createSignal(p.s.accounts.acoustid_key ?? "");
  const saved = () => (p.s.accounts.acoustid_key ?? "") === key().trim();
  return (
    <div data-ui="account-form">
      <ol data-ui="setting-hint">
        <li>{t("acoustid.step1")}</li>
        <li>{t("acoustid.step2")}</li>
      </ol>
      <input
        data-ui="input"
        type="text"
        spellcheck={false}
        autocomplete="off"
        aria-label={t("acoustid.key")}
        placeholder={t("acoustid.key")}
        value={key()}
        onInput={(e) => setKey(e.currentTarget.value)}
      />
      <Dynamic
        component={slot("Button")}
        disabled={saved()}
        onClick={() => patch("accounts", { acoustid_key: key().trim() })}
      >
        {t("common.save")}
      </Dynamic>
    </div>
  );
}

function CloudAccount() {
  const [status, { refetch }] = createResource(() => ipc.cloudStatus().catch(() => null));
  const [mode, setMode] = createSignal<"in" | "up">("in");
  const [email, setEmail] = createSignal("");
  const [password, setPassword] = createSignal("");
  const [name, setName] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const run = async (step: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      await step();
      if (ok) showToast(ok, "success");
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("cloud.failed")} (${detail})` : t("cloud.failed"), "error");
    } finally {
      setBusy(false);
      void refetch();
    }
  };
  const submit = () =>
    run(async () => {
      if (mode() === "in") {
        await ipc.cloudSignIn(email(), password());
        showToast(t("cloud.signedIn"), "success");
      } else {
        const r = await ipc.cloudSignUp(email(), password(), name());
        showToast(t(r.confirm_email ? "cloud.confirmEmail" : "cloud.created"), "success");
      }
      setPassword("");
    });
  return (
    <Show
      when={status()?.signed_in ? status() : null}
      fallback={
        <div data-ui="account-form">
          <p data-ui="setting-hint">{t("cloud.hint")}</p>
          <Dynamic
            component={slot("Tabs")}
            tabs={[
              { id: "in", label: t("cloud.signIn") },
              { id: "up", label: t("cloud.signUp") },
            ]}
            active={mode()}
            onChange={(id: string) => setMode(id === "up" ? "up" : "in")}
          />
          <Show when={mode() === "up"}>
            <input
              data-ui="input"
              type="text"
              autocomplete="nickname"
              aria-label={t("cloud.name")}
              placeholder={t("cloud.name")}
              value={name()}
              onInput={(e) => setName(e.currentTarget.value)}
            />
          </Show>
          <input
            data-ui="input"
            type="email"
            autocomplete="email"
            aria-label={t("cloud.email")}
            placeholder={t("cloud.email")}
            value={email()}
            onInput={(e) => setEmail(e.currentTarget.value)}
          />
          <input
            data-ui="input"
            type="password"
            autocomplete={mode() === "up" ? "new-password" : "current-password"}
            aria-label={t("cloud.password")}
            placeholder={t("cloud.password")}
            value={password()}
            onInput={(e) => setPassword(e.currentTarget.value)}
          />
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy() || !email().includes("@") || password().length < 6}
            onClick={() => void submit()}
          >
            {t(mode() === "in" ? "cloud.signIn" : "cloud.signUp")}
          </Dynamic>
        </div>
      }
    >
      {(s) => (
        <div data-ui="account-form">
          <p data-ui="setting-hint">
            {t("accounts.connectedAs", { user: s().profile?.display_name || s().email || "" })}
            {s().profile ? ` · ${t("cloud.code", { code: s().profile?.friend_code ?? "" })}` : ""}
          </p>
          <input
            data-ui="input"
            type="text"
            aria-label={t("cloud.name")}
            placeholder={s().profile?.display_name ?? t("cloud.name")}
            value={name()}
            onInput={(e) => setName(e.currentTarget.value)}
          />
          <Dynamic
            component={slot("Button")}
            disabled={busy() || !name().trim()}
            onClick={() => void run(() => ipc.cloudSetName(name()), t("cloud.nameSaved"))}
          >
            {t("cloud.saveName")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            disabled={busy()}
            onClick={() => void run(() => ipc.cloudSyncNow(), t("cloud.synced"))}
          >
            {t("cloud.syncNow")}
          </Dynamic>
          <DeviceName />
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={busy()}
            onClick={() => void run(() => ipc.cloudSignOut())}
          >
            {t("cloud.signOut")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}

/** Connect: how this device shows up on the account's other devices. */
function DeviceName() {
  const [value, setValue] = createSignal("");
  const save = async () => {
    try {
      await renameDevice(value());
      setValue("");
      showToast(t("connect.renamed"));
    } catch (e) {
      showToast(String(e), "error");
    }
  };
  return (
    <>
      <p data-ui="setting-hint">{t("connect.nameHint")}</p>
      <input
        data-ui="input"
        type="text"
        maxLength={40}
        aria-label={t("connect.name")}
        placeholder={deviceName() || t("connect.name")}
        value={value()}
        onInput={(e) => setValue(e.currentTarget.value)}
      />
      <Dynamic component={slot("Button")} disabled={!value().trim()} onClick={() => void save()}>
        {t("connect.name")}
      </Dynamic>
    </>
  );
}

function LibrarySourceRow() {
  return (
    <Row label={t("source.label")} hint={t("source.hint")}>
      <LibrarySourceSwitch />
    </Row>
  );
}

/** Buttons that copy the likes of one platform to another. */
function CopyLikes(p: { s: Settings }) {
  const [busy, setBusy] = createSignal(false);
  const pairs = () => {
    const out: [string, string][] = [];
    const ytm = !!p.s.accounts.ytm_user;
    const spotify = !!p.s.accounts.spotify_user;
    if (ytm && spotify) out.push(["ytm", "spotify"], ["spotify", "ytm"]);
    if (spotify) out.push(["sonora", "spotify"]);
    if (ytm) out.push(["sonora", "ytm"]);
    return out;
  };
  const copy = async (from: string, to: string) => {
    setBusy(true);
    try {
      const n = await ipc.libCopyLikes(from, to);
      showToast(
        n > 0 ? t("likes.copying", { n, platform: originLabel(to) }) : t("likes.copyNone"),
        "success",
      );
    } catch {
      showToast(t("likes.copyFailed"), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <For each={pairs()}>
      {([from, to]) => (
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          disabled={busy()}
          onClick={() => void copy(from, to)}
        >
          {t("likes.copyTo", { from: originLabel(from), to: originLabel(to) })}
        </Dynamic>
      )}
    </For>
  );
}

function MirrorRow(p: { s: Settings }) {
  const [status, setStatus] = createSignal<MirrorChanged | null>(null);
  onMount(() => {
    void ipc
      .mirrorStatus()
      .then(setStatus)
      .catch(() => undefined);
    let unlisten: (() => void) | undefined;
    void events.mirrorChanged
      .listen((e) => setStatus(e.payload))
      .then((u) => {
        unlisten = u;
      })
      // Outside Tauri (tests) there is no event bus.
      .catch(() => undefined);
    onCleanup(() => unlisten?.());
  });
  const runNow = async () => {
    try {
      await ipc.mirrorRunNow();
    } catch {
      showToast(t("mirror.failed"), "error");
    }
  };
  const when = (s: number) => new Date(s * 1000).toLocaleTimeString();
  return (
    <Row label={t("mirror.title")} hint={t("mirror.hint")}>
      <div data-ui="account-form">
        <Show
          when={p.s.accounts.spotify_user}
          fallback={
            <p data-ui="setting-hint" role="status">
              {t("mirror.connectSpotify")}
            </p>
          }
        >
          <p data-ui="setting-hint" role="status">
            <Show
              when={status()?.running}
              fallback={
                <Show when={status()?.last_run} fallback={t("mirror.never")}>
                  {(at) =>
                    t("mirror.last", {
                      time: when(at()),
                      pushed: status()?.pushed ?? 0,
                      pulled: status()?.pulled ?? 0,
                    })
                  }
                </Show>
              }
            >
              {t("mirror.running")}
            </Show>
            <Show when={(status()?.pending ?? 0) > 0}>
              {` · ${t("mirror.pending", { n: status()?.pending ?? 0 })}`}
            </Show>
            <Show when={(status()?.unmatched ?? 0) > 0}>
              {` · ${t("mirror.unmatched", { n: status()?.unmatched ?? 0 })}`}
            </Show>
          </p>
          <Show when={status()?.error}>
            {(e) => (
              <p data-ui="setting-hint" role="alert">
                {t("mirror.error", { error: e() })}
              </p>
            )}
          </Show>
          <Dynamic
            component={slot("Button")}
            disabled={status()?.running ?? false}
            onClick={() => void runNow()}
          >
            {t("mirror.runNow")}
          </Dynamic>
          <Show when={status()?.running && status()?.match_total}>
            <p data-ui="setting-hint" role="status">
              {t("likes.syncProgress", {
                done: status()?.match_done ?? 0,
                total: status()?.match_total ?? 0,
              })}
            </p>
          </Show>
          <SyncLikesButton showStatus={false} />
          <RestoreLikesButton />
          <Select<WeeklySource>
            label={t("weekly.source")}
            value={p.s.library.weekly_source ?? "auto"}
            options={[
              { value: "auto", label: t("weekly.source.auto") },
              { value: "spotify", label: "Spotify" },
              { value: "ytm", label: "YouTube Music" },
              { value: "sonora", label: "Sonora" },
            ]}
            onChange={(weekly_source) => patch("library", { weekly_source })}
          />
        </Show>
        <CopyLikes s={p.s} />
      </div>
    </Row>
  );
}

function Accounts(p: { s: Settings }) {
  const [status, { refetch }] = createResource(() => ipc.scrobbleStatus().catch(() => null));
  const refresh = () => void refetch();
  return (
    <Group id="accounts" title={t("settings.section.accounts")}>
      {/* Your Sonora account first, then music platforms, listens, Discord
          and the advanced keys at the end. */}
      <h3 data-ui="settings-subhead">{t("accounts.groupSonora")}</h3>
      <Row label={t("cloud.title")} hint={t("cloud.rowHint")}>
        <CloudAccount />
      </Row>
      <h3 data-ui="settings-subhead">{t("accounts.groupMusic")}</h3>
      <Show
        when={!isAndroid}
        fallback={
          <Row label={t("accounts.onPhone")} hint={t("accounts.onPhoneHint")}>
            <span />
          </Row>
        }
      >
        <Row label="Spotify" hint={t("spotify.hint")}>
          <Spotify s={p.s} />
        </Row>
        <Row label="YouTube Music" hint={t("ytm.recommendation")}>
          <YouTubeMusic s={p.s} />
        </Row>
        <LibrarySourceRow />
        <MirrorRow s={p.s} />
      </Show>
      <h3 data-ui="settings-subhead">{t("accounts.groupListens")}</h3>
      <Row label={t("accounts.scrobbling")} hint={t("accounts.scrobblingHint")}>
        <Check
          label={t("accounts.scrobbling")}
          checked={p.s.accounts.scrobbling}
          onChange={(scrobbling) => patch("accounts", { scrobbling })}
        />
      </Row>
      <Row label="Last.fm">
        <LastFm s={p.s} pending={status()?.lastfm.pending ?? 0} onChange={refresh} />
      </Row>
      <Row label="ListenBrainz">
        <ListenBrainz s={p.s} pending={status()?.listenbrainz.pending ?? 0} onChange={refresh} />
      </Row>
      <Show when={!isAndroid}>
        <h3 data-ui="settings-subhead">Discord</h3>
        <Row label={t("discord.enable")} hint={t("discord.hint")}>
          <Check
            label={t("discord.enable")}
            checked={p.s.accounts.discord_presence ?? false}
            onChange={(discord_presence) => patch("accounts", { discord_presence })}
          />
        </Row>
        <Row label="Discord">
          <Discord s={p.s} />
        </Row>
      </Show>
      <h3 data-ui="settings-subhead">{t("accounts.groupAdvanced")}</h3>
      <Show when={!isAndroid}>
        <Row label="YouTube Data API" hint={t("youtubeApi.hint")}>
          <YouTubeApi s={p.s} />
        </Row>
      </Show>
      <Row label="AcoustID" hint={t("acoustid.hint")}>
        <AcoustId s={p.s} />
      </Row>
    </Group>
  );
}

export default function SettingsView() {
  onMount(() => {
    // /settings/<section> scrolls to that section.
    const section = location.pathname.split("/")[2];
    if (section) document.getElementById(`settings-${section}`)?.scrollIntoView();
  });
  return (
    <section data-ui="view" data-view="settings">
      <Dynamic component={slot("PageTitle")} text={t("nav.settings")} />
      <Show
        when={settings.value}
        fallback={<Dynamic component={slot("Loading")} label={t("common.loading")} />}
      >
        {(s) => (
          <div data-ui="settings">
            <Appearance s={s()} />
            <Playback s={s()} />
            <Downloads s={s()} />
            <Storage s={s()} />
            <LibraryFolders s={s()} />
            <Region s={s()} />
            <Accounts s={s()} />
            <Show when={!isAndroid}>
              <Shortcuts s={s()} />
            </Show>
            <Advanced />
          </div>
        )}
      </Show>
    </section>
  );
}
