// Typed IPC entry point. The only module (with bindings.ts) allowed to talk to Tauri.
import { Channel } from "@tauri-apps/api/core";
import {
  type AppError,
  commands,
  type ExportFormat,
  events,
  type Levels,
  type MergeRequest,
  type PositionUpdate,
  type SmartRules,
  type Track,
} from "./bindings";

export type {
  Album,
  AlbumKind,
  AlbumSummary,
  AppError,
  AppearanceSettings,
  Artist,
  ArtistSummary,
  BasePlatform,
  BrowseLink,
  Candidate,
  ConnectCommand,
  ConnectDevice,
  ConnectInfo,
  DiscordState,
  DjSet,
  DownloadFormat,
  DownloadJob,
  DownloadProgress,
  DownloadStatus,
  DuplicateGroup,
  EnrichChanged,
  EqualizerSettings,
  ExportFormat,
  ForYouShelf,
  Friend,
  GenreWeight,
  Hidden,
  HiddenTrack,
  HomePage,
  HomeShelf,
  ImportReport,
  ItemView,
  JamView,
  JobView,
  Levels,
  LibraryChanged,
  LibraryScope,
  LibrarySource,
  LikesImportProgress,
  LyricLineView,
  LyricsView,
  MergeRequest,
  MirrorChanged,
  MoodCategory,
  MoodSection,
  NewDownload,
  PlaybackState,
  PlayContext,
  PlayEntry,
  PlayerStateView,
  Playlist,
  PlaylistFolder,
  PlaylistInfo,
  PlaylistItem,
  PlaylistPage,
  PlaylistSummary,
  PositionUpdate,
  QueueEntry,
  QueueView,
  RecentContext,
  RepeatMode,
  SearchBoost,
  SearchFilter,
  SearchPage,
  Settings,
  SettingsPatch,
  ShareLinks,
  ShelfItem,
  SmartRules,
  SpotifyHomeItem,
  SpotifyHomeSection,
  StreamFormat,
  Suggestions,
  Summary as StatsSummary,
  TopAlbum,
  TopArtist,
  TopTrack,
  Track,
  TrackFilter,
  TrackSort,
  TrackSortKey,
  TvScreen,
  UnmatchedLike,
  UpdateInfo,
  WatchPlaylist,
  WatchSeed,
  WeeklySource,
} from "./bindings";

export { events };

/** Error thrown by `call` when a command returns `AppError`. */
export class IpcError extends Error {
  readonly code: AppError["code"];

  constructor(err: AppError) {
    super(err.message);
    this.name = "IpcError";
    this.code = err.code;
  }
}

type Result<T, E> = { status: "ok"; data: T } | { status: "error"; error: E };

/** Awaits a generated command and unwraps its `Result`, throwing `IpcError` on failure. */
export async function call<T>(pending: Promise<Result<T, AppError>>): Promise<T> {
  const res = await pending;
  if (res.status === "error") throw new IpcError(res.error);
  return res.data;
}

type Args<F extends (...a: never[]) => unknown> = Parameters<F>;

export const ipc = {
  appReady: () => call(commands.appReady()),
  settingsGet: () => call(commands.settingsGet()),
  settingsSet: (patch: Args<typeof commands.settingsSet>[0]) => call(commands.settingsSet(patch)),
  ytmSearch: (
    query: string,
    filter: Args<typeof commands.ytmSearch>[1] = null,
    continuation: string | null = null,
  ) => call(commands.ytmSearch(query, filter, continuation)),
  ytmSuggestions: (query: string) => call(commands.ytmSuggestions(query)),
  libSearch: (query: string, limit: number) => call(commands.libSearch(query, limit)),
  ytmArtist: (id: string) => call(commands.ytmArtist(id)),
  ytmArtistAlbums: (...a: Args<typeof commands.ytmArtistAlbums>) =>
    call(commands.ytmArtistAlbums(...a)),
  ytmAlbum: (id: string) => call(commands.ytmAlbum(id)),
  ytmPlaylist: (id: string) => call(commands.ytmPlaylist(id)),
  ytmPlaylistContinuation: (token: string) => call(commands.ytmPlaylistContinuation(token)),
  ytmWatchPlaylist: (
    seed: Args<typeof commands.ytmWatchPlaylist>[0],
    radio: boolean,
    continuation: string | null = null,
  ) => call(commands.ytmWatchPlaylist(seed, radio, continuation)),
  libAlbumSetSaved: (...a: Args<typeof commands.libAlbumSetSaved>) =>
    call(commands.libAlbumSetSaved(...a)),
  libAlbumIsSaved: (id: string) => call(commands.libAlbumIsSaved(id)),
  libSavedAlbums: () => call(commands.libSavedAlbums()),
  libArtistSetFollowed: (...a: Args<typeof commands.libArtistSetFollowed>) =>
    call(commands.libArtistSetFollowed(...a)),
  libArtistIsFollowed: (id: string) => call(commands.libArtistIsFollowed(id)),
  libFollowedArtists: () => call(commands.libFollowedArtists()),

  libLikedIds: () => call(commands.libLikedIds()),
  libCopyLikes: (from: string, to: string) => call(commands.libCopyLikes(from, to)),
  libPlaylistUpload: (id: string, platform: string) =>
    call(commands.libPlaylistUpload(id, platform)),
  libSetLiked: (...a: Args<typeof commands.libSetLiked>) => call(commands.libSetLiked(...a)),
  libSetLikedMany: (...a: Args<typeof commands.libSetLikedMany>) =>
    call(commands.libSetLikedMany(...a)),
  libTracksCount: (...a: Args<typeof commands.libTracksCount>) =>
    call(commands.libTracksCount(...a)),
  libTracksRange: (...a: Args<typeof commands.libTracksRange>) =>
    call(commands.libTracksRange(...a)),
  libRecentPlays: (offset: number, limit: number) => call(commands.libRecentPlays(offset, limit)),
  libRecentPlaylists: (limit: number) => call(commands.libRecentPlaylists(limit)),
  libRecentContexts: (limit: number) => call(commands.libRecentContexts(limit)),
  libPlaylistsContaining: (trackIds: string[]) => call(commands.libPlaylistsContaining(trackIds)),
  libDuplicatePlaylists: () => call(commands.libDuplicatePlaylists()),
  libMergeDuplicates: (groups: MergeRequest[]) => call(commands.libMergeDuplicates(groups)),
  djSpeak: (text: string, spanish: boolean) => call(commands.djSpeak(text, spanish)),
  djVoicePrepare: (texts: string[]) => call(commands.djVoicePrepare(texts)),
  djVoiceClip: (text: string) => call(commands.djVoiceClip(text)),
  libHidden: () => call(commands.libHidden()),
  libHideTrack: (track: Track, hide: boolean) => call(commands.libHideTrack(track, hide)),
  libHideArtist: (name: string, hide: boolean) => call(commands.libHideArtist(name, hide)),
  libSetHideExplicit: (on: boolean) => call(commands.libSetHideExplicit(on)),
  ytmSearchBoost: (query: string) => call(commands.ytmSearchBoost(query)),
  videoSource: (track: Track) => call(commands.videoSource(track)),
  shareLinks: (track: Track) => call(commands.shareLinks(track)),
  statsSummary: (from: number, to: number, offsetMin: number) =>
    call(commands.statsSummary(from, to, offsetMin)),
  savePng: (name: string, data: string) => call(commands.savePng(name, data)),
  backupCreate: () => call(commands.backupCreate()),
  backupRestore: () => call(commands.backupRestore()),
  appRestart: () => commands.appRestart(),
  lastCrash: () => commands.lastCrash(),
  spotifyWebSignIn: () => call(commands.spotifyWebSignIn()),
  mirrorStatus: () => commands.mirrorStatus(),
  mirrorRunNow: () => call(commands.mirrorRunNow()),
  mirrorSyncLikes: () => call(commands.mirrorSyncLikes()),
  mirrorImportLikes: () => call(commands.mirrorImportLikes()),
  mirrorRestoreLikes: (probable: boolean) => call(commands.mirrorRestoreLikes(probable)),
  mirrorUnmatchedLikes: () => call(commands.mirrorUnmatchedLikes()),
  mirrorSearchLike: (...a: Args<typeof commands.mirrorSearchLike>) =>
    call(commands.mirrorSearchLike(...a)),
  mirrorChooseLike: (...a: Args<typeof commands.mirrorChooseLike>) =>
    call(commands.mirrorChooseLike(...a)),
  cloudStatus: () => call(commands.cloudStatus()),
  cloudSignUp: (email: string, password: string, name: string) =>
    call(commands.cloudSignUp(email, password, name)),
  cloudSignIn: (email: string, password: string) => call(commands.cloudSignIn(email, password)),
  cloudSignOut: () => call(commands.cloudSignOut()),
  cloudSetName: (name: string) => call(commands.cloudSetName(name)),
  cloudSyncNow: () => call(commands.cloudSyncNow()),
  friendsList: () => call(commands.friendsList()),
  friendsAdd: (code: string) => call(commands.friendsAdd(code)),
  friendsAccept: (id: string) => call(commands.friendsAccept(id)),
  friendsRemove: (id: string) => call(commands.friendsRemove(id)),
  sharedPlaylists: () => call(commands.sharedPlaylists()),
  sharedPlaylistSave: (cloudId: string) => call(commands.sharedPlaylistSave(cloudId)),
  playlistShare: (playlistId: string, shared: boolean, editor: string | null) =>
    call(commands.playlistShare(playlistId, shared, editor)),
  blendMake: (friendId: string) => call(commands.blendMake(friendId)),
  jamList: () => call(commands.jamList()),
  jamStart: () => call(commands.jamStart()),
  jamJoin: (id: string) => call(commands.jamJoin(id)),
  jamLeave: () => call(commands.jamLeave()),
  connectInfo: () => call(commands.connectInfo()),
  connectCommand: (...a: Args<typeof commands.connectCommand>) =>
    call(commands.connectCommand(...a)),
  connectTransferHere: (...a: Args<typeof commands.connectTransferHere>) =>
    call(commands.connectTransferHere(...a)),
  connectTransferTo: (...a: Args<typeof commands.connectTransferTo>) =>
    call(commands.connectTransferTo(...a)),
  connectSetName: (...a: Args<typeof commands.connectSetName>) =>
    call(commands.connectSetName(...a)),
  updateCheck: (url: string) => call(commands.updateCheck(url)),
  updateInstall: (url: string) => call(commands.updateInstall(url)),
  updateDefaultUrl: () => commands.updateDefaultUrl(),
  tvScreens: () => call(commands.tvScreens()),
  tvPair: (code: string) => call(commands.tvPair(code)),
  tvForget: (id: string) => call(commands.tvForget(id)),
  tvPlay: (id: string, videoIds: string[], index: number, atMs: number) =>
    call(commands.tvPlay(id, videoIds, index, atMs)),
  tvControl: (id: string, action: string) => call(commands.tvControl(id, action)),
  spotifyHome: (timeZone: string, refresh: boolean) =>
    call(commands.spotifyHome(timeZone, refresh)),

  libPlaylists: () => call(commands.libPlaylists()),
  libPlaylistGet: (id: string) => call(commands.libPlaylistGet(id)),
  libPlaylistCreate: (...a: Args<typeof commands.libPlaylistCreate>) =>
    call(commands.libPlaylistCreate(...a)),
  libPlaylistUpdate: (...a: Args<typeof commands.libPlaylistUpdate>) =>
    call(commands.libPlaylistUpdate(...a)),
  libPlaylistSetCover: (...a: Args<typeof commands.libPlaylistSetCover>) =>
    call(commands.libPlaylistSetCover(...a)),
  libPlaylistSetPinned: (id: string, pinned: boolean) =>
    call(commands.libPlaylistSetPinned(id, pinned)),
  libPlaylistDelete: (id: string) => call(commands.libPlaylistDelete(id)),
  libPlaylistDuplicate: (id: string, name: string) => call(commands.libPlaylistDuplicate(id, name)),
  libPlaylistMove: (...a: Args<typeof commands.libPlaylistMove>) =>
    call(commands.libPlaylistMove(...a)),
  libPlaylistItems: (id: string, offset: number, limit: number) =>
    call(commands.libPlaylistItems(id, offset, limit)),
  libPlaylistAdd: (...a: Args<typeof commands.libPlaylistAdd>) =>
    call(commands.libPlaylistAdd(...a)),
  libPlaylistRemove: (id: string, itemIds: number[]) =>
    call(commands.libPlaylistRemove(id, itemIds)),
  libPlaylistMoveItem: (...a: Args<typeof commands.libPlaylistMoveItem>) =>
    call(commands.libPlaylistMoveItem(...a)),
  libPlaylistImportRemote: (...a: Args<typeof commands.libPlaylistImportRemote>) =>
    call(commands.libPlaylistImportRemote(...a)),
  libPlaylistFindRemote: (remoteId: string) => call(commands.libPlaylistFindRemote(remoteId)),
  libPlaylistSetKeepDownloaded: (id: string, keep: boolean) =>
    call(commands.libPlaylistSetKeepDownloaded(id, keep)),

  dlEnqueue: (...a: Args<typeof commands.dlEnqueue>) => call(commands.dlEnqueue(...a)),
  enrichTracks: (ids: string[]) => commands.enrichTracks(ids),
  enrichStatus: () => commands.enrichStatus(),
  dlList: (limit: number) => call(commands.dlList(limit)),
  dlPause: (ids: number[] | null = null) => call(commands.dlPause(ids)),
  dlResume: (ids: number[] | null = null) => call(commands.dlResume(ids)),
  dlCancel: (ids: number[]) => call(commands.dlCancel(ids)),
  dlClearFinished: () => call(commands.dlClearFinished()),
  dlRemove: (trackId: string) => call(commands.dlRemove(trackId)),
  dlDownloadedIds: () => call(commands.dlDownloadedIds()),
  dlFolder: () => commands.dlFolder(),

  toolsStatus: () => commands.toolsStatus(),
  toolsUpdate: () => call(commands.toolsUpdate()),
  diagnostics: () => commands.diagnostics(),
  audioOutputDevices: () => call(commands.audioOutputDevices()),
  cacheUsage: () => call(commands.cacheUsage()),
  miniPlayerToggle: () => call(commands.miniPlayerToggle()),
  openDownloadsFolder: () => call(commands.openDownloadsFolder()),
  cacheClear: (kind: Args<typeof commands.cacheClear>[0]) => call(commands.cacheClear(kind)),
  pickFolder: () => commands.pickFolder(),
  appFlagGet: (key: string) => call(commands.appFlagGet(key)),
  appFlagSet: (key: string, value: string) => call(commands.appFlagSet(key, value)),

  playerPlay: (...a: Args<typeof commands.playerPlay>) => call(commands.playerPlay(...a)),
  playerToggle: () => commands.playerToggle(),
  playerPause: () => commands.playerPause(),
  playerResume: () => commands.playerResume(),
  playerNext: () => commands.playerNext(),
  playerPrevious: () => commands.playerPrevious(),
  playerSeek: (ms: number) => commands.playerSeek(Math.max(0, Math.round(ms))),
  playerSetVolume: (v: number) => commands.playerSetVolume(v),
  playerSetMuted: (m: boolean) => commands.playerSetMuted(m),
  playerSetShuffle: (on: boolean) => commands.playerSetShuffle(on),
  playerSetSmartShuffle: (on: boolean) => commands.playerSetSmartShuffle(on),
  playerSetRepeat: (...a: Args<typeof commands.playerSetRepeat>) => commands.playerSetRepeat(...a),
  playerState: () => commands.playerState(),
  ytmHome: () => call(commands.ytmHome()),
  ytmSignInCookies: (cookies: string) => call(commands.ytmSignInCookies(cookies)),
  ytmSignInWindow: () => call(commands.ytmSignInWindow()),
  ytmSessionExpired: () => commands.ytmSessionExpired(),
  ytmSignOut: () => call(commands.ytmSignOut()),
  ytmSyncLibrary: () => call(commands.ytmSyncLibrary()),
  spotifySignIn: () => call(commands.spotifySignIn()),
  spotifySignOut: () => call(commands.spotifySignOut()),
  youtubeApiSignIn: (clientId: string, clientSecret: string) =>
    call(commands.youtubeApiSignIn(clientId, clientSecret)),
  youtubeApiSignOut: () => call(commands.youtubeApiSignOut()),
  syncProviders: () => commands.syncProviders(),
  syncRemotePlaylists: (provider: string) => call(commands.syncRemotePlaylists(provider)),
  syncStart: (...a: Args<typeof commands.syncStart>) => call(commands.syncStart(...a)),
  syncJobs: () => call(commands.syncJobs()),
  syncJobItems: (id: number) => call(commands.syncJobItems(id)),
  syncChoose: (id: number, position: number, candidate: string | null) =>
    call(commands.syncChoose(id, position, candidate)),
  syncSearch: (id: number, position: number, query: string) =>
    call(commands.syncSearch(id, position, query)),
  syncResume: (id: number) => call(commands.syncResume(id)),
  syncCancel: (id: number) => call(commands.syncCancel(id)),
  syncSaveReport: (id: number) => call(commands.syncSaveReport(id)),
  searchHistoryList: (prefix: string, limit: number) =>
    call(commands.searchHistoryList(prefix, limit)),
  searchHistoryRemove: (query: string) => call(commands.searchHistoryRemove(query)),
  searchHistoryClear: () => call(commands.searchHistoryClear()),
  libFolders: () => call(commands.libFolders()),
  dlFfmpegStatus: () => commands.dlFfmpegStatus(),
  dlFfmpegInstall: () => call(commands.dlFfmpegInstall()),
  libPlaylistExport: (id: string, format: ExportFormat) =>
    call(commands.libPlaylistExport(id, format)),
  libExportAll: (format: ExportFormat) => call(commands.libExportAll(format)),
  libPlaylistImport: () => call(commands.libPlaylistImport()),
  libPlaylistDuplicates: (id: string) => call(commands.libPlaylistDuplicates(id)),
  libPlaylistMerge: (ids: string[], name: string) => call(commands.libPlaylistMerge(ids, name)),
  libSmartCreate: (name: string, rules: SmartRules) => call(commands.libSmartCreate(name, rules)),
  libSmartUpdate: (id: string, rules: SmartRules) => call(commands.libSmartUpdate(id, rules)),
  libSmartPreview: (rules: SmartRules) => call(commands.libSmartPreview(rules)),
  localRescan: () => commands.localRescan(),
  localScanStatus: () => commands.localScanStatus(),
  libFolderCreate: (name: string, parent: string | null) =>
    call(commands.libFolderCreate(name, parent)),
  libFolderRename: (id: string, name: string) => call(commands.libFolderRename(id, name)),
  libFolderDelete: (id: string) => call(commands.libFolderDelete(id)),
  libPlaylistSetFolder: (id: string, folder: string | null) =>
    call(commands.libPlaylistSetFolder(id, folder)),
  ytmCharts: () => call(commands.ytmCharts()),
  ytmNewReleases: () => call(commands.ytmNewReleases()),
  ytmMoodCategories: () => call(commands.ytmMoodCategories()),
  ytmMoodPlaylists: (params: string) => call(commands.ytmMoodPlaylists(params)),
  discoveryMixes: () => call(commands.discoveryMixes()),
  discoveryNewReleases: () => call(commands.discoveryNewReleases()),
  discoveryRefreshWeekly: () => call(commands.discoveryRefreshWeekly()),
  tasteGenres: () => call(commands.tasteGenres()),
  djRequest: (...a: Args<typeof commands.djRequest>) => call(commands.djRequest(...a)),
  tasteForYou: (...a: Args<typeof commands.tasteForYou>) => call(commands.tasteForYou(...a)),
  playlistRecommendations: (...a: Args<typeof commands.playlistRecommendations>) =>
    call(commands.playlistRecommendations(...a)),
  discordStatus: () => commands.discordStatus(),
  scrobbleStatus: () => call(commands.scrobbleStatus()),
  scrobbleLastfmBegin: (apiKey: string, apiSecret: string) =>
    call(commands.scrobbleLastfmBegin(apiKey, apiSecret)),
  scrobbleLastfmFinish: () => call(commands.scrobbleLastfmFinish()),
  scrobbleListenbrainzConnect: (token: string) => call(commands.scrobbleListenbrainzConnect(token)),
  scrobbleDisconnect: (...a: Args<typeof commands.scrobbleDisconnect>) =>
    call(commands.scrobbleDisconnect(...a)),
  lyricsGet: (...a: Args<typeof commands.lyricsGet>) => call(commands.lyricsGet(...a)),
  lyricsSetOffset: (trackId: string, offsetMs: number) =>
    call(commands.lyricsSetOffset(trackId, Math.round(offsetMs))),
  playerSetSleepTimer: (minutes: number | null, endOfTrack: boolean) =>
    commands.playerSetSleepTimer(minutes, endOfTrack),
  /** Opens the 4 Hz position stream; `onPosition` runs for every update. */
  playerSubscribePosition: (onPosition: (p: PositionUpdate) => void) => {
    const channel = new Channel<PositionUpdate>();
    channel.onmessage = onPosition;
    return commands.playerSubscribePosition(channel);
  },
  /** Opens the 30 Hz level stream (RMS per channel, 0–1). */
  playerSubscribeLevels: (onLevels: (l: Levels) => void) => {
    const channel = new Channel<Levels>();
    channel.onmessage = onLevels;
    return commands.playerSubscribeLevels(channel);
  },
  playerUnsubscribeLevels: () => commands.playerUnsubscribeLevels(),

  queueGet: (offset: number, limit: number) => commands.queueGet(offset, limit),
  queuePlayNext: (...a: Args<typeof commands.queuePlayNext>) => call(commands.queuePlayNext(...a)),
  queueAdd: (...a: Args<typeof commands.queueAdd>) => call(commands.queueAdd(...a)),
  queueRemove: (entryIds: number[]) => commands.queueRemove(entryIds),
  queueMove: (entryId: number, index: number) => commands.queueMove(entryId, index),
  queueClear: () => commands.queueClear(),
};
