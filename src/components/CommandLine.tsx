// `sonora>` command line and the text shell's global keys (Terminal theme,
// docs/themes/05-terminal.md): `:` opens the prompt, `/` the search box,
// 1–9 and 0 switch sections, Escape leaves the current mode. Everything here
// also exists in menus; the prompt is only a shortcut.
import { useNavigate } from "@solidjs/router";
import { createSignal, onCleanup, onMount } from "solid-js";
import { playTracks } from "../hooks/trackActions";
import { type MessageKey, t } from "../i18n";
import { ipc, type Track } from "../ipc";
import { COMMAND_NAMES, complete, parseCommand } from "../lib/commands";
import { artistNames } from "../lib/format";
import { NAV_ITEMS } from "../routes";
import { downloadTracks } from "../stores/downloads";
import { toggleLiked } from "../stores/library";
import { player, playerActions } from "../stores/player";
import { settings, updateSettings } from "../stores/settings";
import { togglePanel } from "../stores/ui";
import { isThemeId, THEMES } from "../themes/registry";

/** Lines typed this session, newest last (shared by every mount). */
const history: string[] = [];

function typing(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el) return false;
  return el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName);
}

export default function CommandLine() {
  const navigate = useNavigate();
  const [line, setLine] = createSignal("");
  const [output, setOutput] = createSignal("");
  let input: HTMLInputElement | undefined;
  let recall = history.length;

  const say = (key: MessageKey, vars?: Record<string, string | number>) => setOutput(t(key, vars));

  const current = (): Track | undefined => player.value?.current?.track;

  const run = async (text: string) => {
    const cmd = parseCommand(text);
    switch (cmd.kind) {
      case "empty":
        return;
      case "error":
        return say(cmd.reason === "unknown" ? "term.unknown" : "term.badArgument", {
          name: cmd.name,
        });
      case "help":
        return say("term.help", { commands: COMMAND_NAMES.join(" ") });
      case "play": {
        setOutput("…");
        const page = await ipc.ytmSearch(cmd.query, "songs", null).catch(() => null);
        const found = page?.items.find((i) => i.type === "track");
        if (found?.type !== "track") return say("term.noResults", { query: cmd.query });
        await playTracks({ kind: "tracks" }, [found.item], 0);
        return say("term.playing", { title: `${found.item.title} — ${artistNames(found.item)}` });
      }
      case "search":
        navigate(`/search?q=${encodeURIComponent(cmd.query)}`);
        return setOutput("");
      case "queue":
        togglePanel("queue");
        return setOutput("");
      case "next":
        await playerActions.next();
        return setOutput("");
      case "prev":
        await playerActions.previous();
        return setOutput("");
      case "vol":
        await playerActions.setVolume(cmd.value / 100);
        return say("term.volume", { value: cmd.value });
      case "seek":
        await playerActions.seek(cmd.ms);
        return setOutput("");
      case "shuffle":
        await ipc.playerSetShuffle(cmd.on);
        return setOutput("");
      case "repeat":
        await ipc.playerSetRepeat(cmd.mode);
        return setOutput("");
      case "like": {
        const tr = current();
        if (!tr) return say("term.noTrack");
        await toggleLiked(tr);
        return setOutput("");
      }
      case "dl": {
        const tr = current();
        if (!tr) return say("term.noTrack");
        await downloadTracks([tr]);
        return say("term.downloading", { title: tr.title });
      }
      case "theme": {
        const appearance = settings.value?.appearance;
        if (!isThemeId(cmd.id) || !appearance) return say("term.themeUnknown", { id: cmd.id });
        await updateSettings({ appearance: { ...appearance, theme: cmd.id } });
        return setOutput("");
      }
    }
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter") {
      e.preventDefault();
      const text = line().trim();
      if (text && history[history.length - 1] !== text) history.push(text);
      recall = history.length;
      setLine("");
      void run(text).catch(() => say("term.failed"));
    } else if (e.key === "Tab") {
      e.preventDefault();
      const done = complete(line(), Object.keys(THEMES));
      setLine(done.line);
      setOutput(done.candidates.length > 1 ? done.candidates.join("  ") : "");
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      recall = Math.max(0, Math.min(history.length, recall + (e.key === "ArrowUp" ? -1 : 1)));
      setLine(history[recall] ?? "");
    } else if (e.key === "Escape") {
      setLine("");
      input?.blur();
    }
  };

  // Global keys of the text shell (not while typing somewhere else).
  const onGlobalKey = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
    if (e.key === "Escape" && document.activeElement instanceof HTMLElement) {
      if (document.activeElement !== document.body) document.activeElement.blur();
      return;
    }
    if (typing(e.target)) return;
    if (e.key === ":") {
      e.preventDefault();
      input?.focus();
    } else if (e.key === "/") {
      e.preventDefault();
      document.querySelector<HTMLInputElement>('[data-ui="search-box"] input')?.focus();
    } else if (/^[0-9]$/.test(e.key)) {
      const item = NAV_ITEMS[(Number(e.key) + 9) % 10];
      if (item) {
        e.preventDefault();
        navigate(item.href);
      }
    }
  };
  onMount(() => document.addEventListener("keydown", onGlobalKey));
  onCleanup(() => document.removeEventListener("keydown", onGlobalKey));

  return (
    <div data-ui="command-line">
      <label data-ui="command-prompt">
        <span aria-hidden="true">sonora&gt;</span>
        <input
          ref={input}
          type="text"
          spellcheck={false}
          autocomplete="off"
          aria-label={t("term.prompt")}
          aria-describedby="command-output"
          value={line()}
          onInput={(e) => setLine(e.currentTarget.value)}
          onKeyDown={onKeyDown}
        />
      </label>
      <output id="command-output" data-ui="command-output" aria-live="polite">
        {output()}
      </output>
    </div>
  );
}
