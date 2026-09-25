// Search box with debounced autocomplete (150 ms) and keyboard navigation.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { Icon } from "./Icon";
import { FOCUS_SEARCH_EVENT } from "./Shortcuts";

const DEBOUNCE_MS = 150;

export default function SearchBox(props: {
  value: string;
  onSubmit: (q: string) => void;
  autofocus?: boolean;
}) {
  const [text, setText] = createSignal(props.value);
  const [suggestions, setSuggestions] = createSignal<string[]>([]);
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

  const fetchSuggestions = (q: string) => {
    clearTimeout(timer);
    if (!q.trim()) {
      setSuggestions([]);
      return;
    }
    timer = setTimeout(async () => {
      const mine = ++seq;
      try {
        const s = await ipc.ytmSuggestions(q);
        if (mine === seq) {
          setSuggestions(s.queries.slice(0, 8));
          setActive(-1);
        }
      } catch {
        // Autocomplete is best-effort (offline, rate limits).
      }
    }, DEBOUNCE_MS);
  };

  const submit = (q: string) => {
    setText(q);
    setOpen(false);
    clearTimeout(timer);
    props.onSubmit(q);
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const list = suggestions();
    if (e.key === "ArrowDown" && list.length) {
      e.preventDefault();
      setOpen(true);
      setActive((i) => (i + 1) % list.length);
    } else if (e.key === "ArrowUp" && list.length) {
      e.preventDefault();
      setActive((i) => (i <= 0 ? list.length - 1 : i - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      submit(list[active()] ?? text());
    } else if (e.key === "Escape") {
      setOpen(false);
    }
  };

  return (
    <div data-ui="search-box">
      <Icon name="search" />
      <input
        type="search"
        role="combobox"
        aria-expanded={open() && suggestions().length > 0}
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
          fetchSuggestions(e.currentTarget.value);
        }}
        onFocus={() => setOpen(true)}
        onBlur={() => setTimeout(() => setOpen(false), 120)}
        onKeyDown={onKeyDown}
      />
      <Show when={open() && suggestions().length > 0}>
        <div id="search-suggestions" data-ui="suggestions" role="listbox">
          <For each={suggestions()}>
            {(s, i) => (
              <div
                id={`suggestion-${i()}`}
                role="option"
                tabIndex={-1}
                aria-selected={i() === active()}
                onPointerDown={(e) => {
                  e.preventDefault();
                  submit(s);
                }}
              >
                <Icon name="search" size={16} />
                {s}
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}
