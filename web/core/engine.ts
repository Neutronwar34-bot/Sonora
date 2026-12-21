// Audio output of the web version. First choice: the song's audio through
// the site's /api/stream proxy in an <audio> element (no ads, like the
// desktop). If YouTube refuses the server, the official YouTube player (an
// iframe) plays that song instead.
import { streamUrl } from "./ytm";

export interface EngineEvents {
  onPlaying(): void;
  onPaused(): void;
  onBuffering(): void;
  onEnded(): void;
  onError(message: string): void;
  onDuration(ms: number): void;
}

interface Output {
  load(videoId: string, startMs: number, autoplay: boolean): void;
  play(): Promise<void>;
  pause(): void;
  seek(ms: number): void;
  setVolume(v: number, muted: boolean): void;
  setRate(rate: number): void;
  positionMs(): number;
  durationMs(): number;
  stop(): void;
}

class AudioOutput implements Output {
  readonly el: HTMLAudioElement;
  constructor(ev: EngineEvents & { onFail(): void }) {
    this.el = new Audio();
    this.el.preload = "auto";
    this.el.addEventListener("playing", () => ev.onPlaying());
    this.el.addEventListener("pause", () => {
      if (!this.el.ended) ev.onPaused();
    });
    this.el.addEventListener("waiting", () => ev.onBuffering());
    this.el.addEventListener("ended", () => ev.onEnded());
    this.el.addEventListener("durationchange", () => {
      if (Number.isFinite(this.el.duration)) ev.onDuration(this.el.duration * 1000);
    });
    this.el.addEventListener("error", () => {
      if (this.el.getAttribute("src")) ev.onFail();
    });
  }
  load(videoId: string, startMs: number, autoplay: boolean) {
    this.el.src = streamUrl(videoId);
    if (startMs > 0) this.el.currentTime = startMs / 1000;
    if (autoplay) void this.play();
  }
  async play() {
    try {
      await this.el.play();
    } catch (e) {
      // Autoplay blocked until the visitor touches the page: wait paused.
      if (e instanceof DOMException && e.name === "NotAllowedError")
        this.el.dispatchEvent(new Event("pause"));
    }
  }
  pause() {
    this.el.pause();
  }
  seek(ms: number) {
    this.el.currentTime = ms / 1000;
  }
  setVolume(v: number, muted: boolean) {
    this.el.volume = Math.min(1, Math.max(0, v));
    this.el.muted = muted;
  }
  setRate(rate: number) {
    this.el.playbackRate = rate;
  }
  positionMs() {
    return this.el.currentTime * 1000;
  }
  durationMs() {
    return Number.isFinite(this.el.duration) ? this.el.duration * 1000 : 0;
  }
  stop() {
    this.el.pause();
    this.el.removeAttribute("src");
    this.el.load();
  }
}

// --- YouTube iframe fallback -------------------------------------------------

interface YtPlayer {
  loadVideoById(o: { videoId: string; startSeconds?: number }): void;
  cueVideoById(o: { videoId: string; startSeconds?: number }): void;
  playVideo(): void;
  pauseVideo(): void;
  stopVideo(): void;
  seekTo(s: number, allowSeekAhead: boolean): void;
  setVolume(v: number): void;
  mute(): void;
  unMute(): void;
  setPlaybackRate(r: number): void;
  getCurrentTime(): number;
  getDuration(): number;
}

declare global {
  interface Window {
    YT?: { Player: new (el: HTMLElement, o: object) => YtPlayer };
    onYouTubeIframeAPIReady?: () => void;
  }
}

let ytApi: Promise<void> | null = null;
function loadYtApi(): Promise<void> {
  ytApi ??= new Promise((resolve, reject) => {
    if (window.YT?.Player) return resolve();
    window.onYouTubeIframeAPIReady = () => resolve();
    const s = document.createElement("script");
    s.src = "https://www.youtube.com/iframe_api";
    s.onerror = () => reject(new Error("YouTube player unavailable"));
    document.head.append(s);
  });
  return ytApi;
}

class IframeOutput implements Output {
  private player: YtPlayer | null = null;
  private ready: Promise<YtPlayer> | null = null;
  private volume = 0.8;
  private muted = false;
  private rate = 1;
  constructor(private ev: EngineEvents) {}

  private get(): Promise<YtPlayer> {
    this.ready ??= loadYtApi().then(
      () =>
        new Promise<YtPlayer>((resolve) => {
          const host = document.createElement("div");
          // Kept in the page (browsers pause hidden media) but out of sight.
          host.style.cssText =
            "position:fixed;right:0;bottom:0;width:200px;height:200px;opacity:0.01;pointer-events:none;z-index:-1";
          const el = document.createElement("div");
          host.append(el);
          document.body.append(host);
          const YT = window.YT;
          if (!YT) throw new Error("YouTube player unavailable");
          const p = new YT.Player(el, {
            width: 200,
            height: 200,
            playerVars: { autoplay: 0, controls: 0, playsinline: 1 },
            events: {
              onReady: () => {
                this.player = p;
                resolve(p);
              },
              onStateChange: (e: { data: number }) => {
                if (e.data === 1) {
                  this.ev.onDuration(p.getDuration() * 1000);
                  this.ev.onPlaying();
                } else if (e.data === 2) this.ev.onPaused();
                else if (e.data === 3) this.ev.onBuffering();
                else if (e.data === 0) this.ev.onEnded();
              },
              onError: (e: { data: number }) => this.ev.onError(`YouTube error ${e.data}`),
            },
          });
        }),
    );
    return this.ready;
  }

  load(videoId: string, startMs: number, autoplay: boolean) {
    void this.get().then(
      (p) => {
        const o = { videoId, startSeconds: startMs / 1000 };
        if (autoplay) p.loadVideoById(o);
        else p.cueVideoById(o);
        this.apply(p);
      },
      (e: unknown) => this.ev.onError(String(e)),
    );
  }
  private apply(p: YtPlayer) {
    p.setVolume(Math.round(this.volume * 100));
    if (this.muted) p.mute();
    else p.unMute();
    p.setPlaybackRate(this.rate);
  }
  async play() {
    (await this.get()).playVideo();
  }
  pause() {
    this.player?.pauseVideo();
  }
  seek(ms: number) {
    this.player?.seekTo(ms / 1000, true);
  }
  setVolume(v: number, muted: boolean) {
    this.volume = v;
    this.muted = muted;
    if (this.player) this.apply(this.player);
  }
  setRate(rate: number) {
    this.rate = rate;
    this.player?.setPlaybackRate(rate);
  }
  positionMs() {
    return (this.player?.getCurrentTime() ?? 0) * 1000;
  }
  durationMs() {
    return (this.player?.getDuration() ?? 0) * 1000;
  }
  stop() {
    this.player?.stopVideo();
  }
}

/** One output at a time: the proxy first, the iframe for songs it can't play. */
export class Engine {
  private audio: AudioOutput;
  private iframe: IframeOutput;
  private active: Output;
  private current: { id: string; autoplay: boolean } | null = null;
  /** After the proxy failed this many songs in a row, go straight to the iframe. */
  private proxyFailures = 0;

  constructor(ev: EngineEvents) {
    this.audio = new AudioOutput({
      ...ev,
      onFail: () => this.fallback(),
    });
    this.iframe = new IframeOutput(ev);
    this.active = this.audio;
  }

  private fallback() {
    if (!this.current || this.active === this.iframe) return;
    this.proxyFailures += 1;
    const pos = this.audio.positionMs();
    this.audio.stop();
    this.active = this.iframe;
    this.iframe.load(this.current.id, pos, true);
  }

  load(videoId: string, startMs: number, autoplay: boolean) {
    this.active.stop();
    this.current = { id: videoId, autoplay };
    this.active = this.proxyFailures >= 3 ? this.iframe : this.audio;
    this.active.load(videoId, startMs, autoplay);
    if (this.active === this.audio) {
      // A song that played through the proxy resets the count.
      this.audio.el.addEventListener("playing", () => (this.proxyFailures = 0), { once: true });
    }
  }
  play() {
    return this.active.play();
  }
  pause() {
    this.active.pause();
  }
  seek(ms: number) {
    this.active.seek(ms);
  }
  setVolume(v: number, muted: boolean) {
    this.audio.setVolume(v, muted);
    this.iframe.setVolume(v, muted);
  }
  setRate(rate: number) {
    this.audio.setRate(rate);
    this.iframe.setRate(rate);
  }
  positionMs() {
    return this.active.positionMs();
  }
  durationMs() {
    return this.active.durationMs();
  }
  stop() {
    this.current = null;
    this.active.stop();
  }
}
