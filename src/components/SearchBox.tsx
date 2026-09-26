// Search box with debounced autocomplete (150 ms) and keyboard navigation.
// Empty and focused it lists recent searches; while typing, matching recent
// searches come first, then YouTube Music suggestions.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { Icon } from "./Icon";
import { FOCUS_SEARCH_EVENT } from "./Shortcuts";

const DEBOUNCE_MS = 150;
const MAX_ITEMS = 8;
/** Recent searches shown above remote suggestions while typing. */
const MAX_HISTORY_WHILE_TYPING = 3;

interface Item {
  text: string;
  recent: boolean;
}

/** Recent searches first, then suggestions not already listed (case-insensitive). */
export function mergeSuggestions(recent: string[], remote: string[], max = MAX_ITEMS): Item[] {
  const seen = new Set<string>();
  const out: Item[] = [];
  for (const [list, isRecent] of [
    [recent, true],
    [remote, false],
  ] as const) {
    for (const text of list) {
      const key = text.toLowerCase();
      if (seen.has(key) || out.length >= max) continue;
      seen.add(key);
      out.push({ text, recent: isRecent });
    }
  }
  return out;
}

export default function SearchBox(props: {
  value: string;
  onSubmit: (q: string) => void;
  autofocus?: boolean;
}) {
  const [text, setText] = createSignal(props.value);
  const [items, setItems] = createSignal<Item[]>([]);
  const [active, setActive] = createSignal(-1);
  const [open, setOpen] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  let input: HTMLInputElement | undefined;
  onCleanup(() => clearTimeout(timer));
  // The `autofocus` attribute only applies on page load, not after client-side navigation.
  onMount(() => {
    if (props.autofocus) input?.focus();
    const focus = () => {
      input?.focus();
      input?.select();
    };
    window.addEventListener(FOCUS_SEARCH_EVENT, focus);
    onCleanup(() => window.removeEventListener(FOCUS_SEARCH_EVENT, focus));
  });

  const refresh = async (q: string) => {
    clearTimeout(timer);
    const mine = ++seq;
    const recent = await ipc
      .searchHistoryList(q, q.trim() ? MAX_HISTORY_WHILE_TYPING : MAX_ITEMS)
      .catch(() => [] as string[]);
    if (mine !== seq) return;
    setItems(mergeSuggestions(recent, []));
    setActive(-1);
    if (!q.trim()) return;
    timer = setTimeout(async () => {
      try {
        const s = await ipc.ytmSuggestions(q);
        if (mine === seq) setItems(mergeSuggestions(recent, s.queries));
      } catch {
        // Autocomplete is best-effort (offline, rate limits).
      }
    }, DEBOUNCE_MS);
  };

  const submit = (q: string) => {
    if (!q.trim()) return;
    setText(q);
    setOpen(false);
    clearTimeout(timer);
    props.onSubmit(q);
  };

  const forget = async (q: string) => {
    await ipc.searchHistoryRemove(q).catch(() => undefined);
    setItems((list) => list.filter((i) => i.text !== q));
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const list = items();
    if (e.key === "ArrowDown" && list.length) {
      e.preventDefault();
      setOpen(true);
      setActive((i) => (i + 1) % list.length);
    } else if (e.key === "ArrowUp" && list.length) {
      e.preventDefault();
      setActive((i) => (i <= 0 ? list.length - 1 : i - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      submit(list[active()]?.text ?? text());
    } else if (e.key === "Escape") {
      setOpen(false);
    } else if (e.key === "Delete" && e.shiftKey && list[active()]?.recent) {
      // Shift+Delete forgets the highlighted recent search.
      e.preventDefault();
      void forget(list[active()].text);
    }
  };

  return (
    <div data-ui="search-box">
      <Icon name="search" />
      <input
        type="search"
        role="combobox"
        aria-expanded={open() && items().length > 0}
        value={text()}
        placeholder={t("search.placeholder")}
        aria-label={t("nav.search")}
        aria-autocomplete="list"
        aria-controls="search-suggestions"
        aria-activedescendant={active() >= 0 ? `suggestion-${active()}` : undefined}
        ref={input}
        onInput={(e) => {
          setText(e.currentTarget.value);
          setOpen(true);
          void refresh(e.currentTarget.value);
        }}
        onFocus={() => {
          setOpen(true);
          void refresh(text());
        }}
        onBlur={() => setTimeout(() => setOpen(false), 120)}
        onKeyDown={onKeyDown}
      />
      <Show when={open() && items().length > 0}>
        <div
          id="search-suggestions"
          data-ui="suggestions"
          role="listbox"
          aria-label={t("search.suggestions")}
        >
          <For each={items()}>
            {(s, i) => (
              <div
                id={`suggestion-${i()}`}
                role="option"
                tabIndex={-1}
                aria-selected={i() === active()}
                data-recent={s.recent || undefined}
                onPointerDown={(e) => {
                  e.preventDefault();
                  submit(s.text);
                }}
              >
                <Icon name={s.recent ? "history" : "search"} size={16} />
                <span data-ui="suggestion-text">{s.text}</span>
                <Show when={s.recent}>
                  <button
                    type="button"
                    data-ui="suggestion-remove"
                    tabIndex={-1}
                    aria-label={t("search.forget", { query: s.text })}
                    title={t("search.forget", { query: s.text })}
                    onPointerDown={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      void forget(s.text);
                    }}
                  >
                    <Icon name="close" size={14} />
                  </button>
                </Show>
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
