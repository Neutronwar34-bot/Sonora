// Visual editor for smart playlist rules, with a live count of matching
// songs (docs/specs/playlists-export.md). Used to create and to edit.
import { useNavigate } from "@solidjs/router";
import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import { createStore, produce, unwrap } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import { type MessageKey, t } from "../i18n";
import { ipc, type SmartRules } from "../ipc";
import type { Field, Op, Rule, RuleValue } from "../ipc/bindings";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

type Kind = "text" | "number" | "bool" | "date";

export const FIELDS: { id: Field; kind: Kind; label: MessageKey }[] = [
  { id: "title", kind: "text", label: "smart.field.title" },
  { id: "artist", kind: "text", label: "smart.field.artist" },
  { id: "album", kind: "text", label: "smart.field.album" },
  { id: "kind", kind: "text", label: "smart.field.kind" },
  { id: "year", kind: "number", label: "smart.field.year" },
  { id: "duration_ms", kind: "number", label: "smart.field.duration" },
  { id: "play_count", kind: "number", label: "smart.field.plays" },
  { id: "skip_count", kind: "number", label: "smart.field.skips" },
  { id: "liked", kind: "bool", label: "smart.field.liked" },
  { id: "downloaded", kind: "bool", label: "smart.field.downloaded" },
  { id: "added_at", kind: "date", label: "smart.field.added" },
  { id: "last_played_at", kind: "date", label: "smart.field.lastPlayed" },
];

export const OPS: Record<Kind, Op[]> = {
  text: ["contains", "not_contains", "is", "is_not", "starts_with"],
  number: ["gt", "lt", "is", "is_not", "between"],
  bool: ["is", "is_not"],
  date: ["in_last_days", "not_in_last_days"],
};

const kindOf = (f: Field): Kind => FIELDS.find((x) => x.id === f)?.kind ?? "text";

/** A sensible starting value for a field and operator. */
export function defaultValue(field: Field, op: Op): RuleValue {
  const kind = kindOf(field);
  if (kind === "bool") return true;
  if (kind === "date") return 30;
  if (kind === "number") {
    const base = field === "duration_ms" ? 240_000 : field === "year" ? 2000 : 1;
    return op === "between" ? [base, base * 2] : base;
  }
  return "";
}

/** Rules the backend will accept: text rules need some text. */
export function isComplete(rules: SmartRules): boolean {
  return rules.rules.every((r) => kindOf(r.field) !== "text" || String(r.value).trim() !== "");
}

const DURATION_UNIT = 60_000; // durations are edited in minutes

function ValueInput(p: { rule: Rule; onChange: (v: RuleValue) => void }) {
  const kind = () => kindOf(p.rule.field);
  const scale = () => (p.rule.field === "duration_ms" ? DURATION_UNIT : 1);
  const num = (v: string) => Number(v) * scale();
  const show = (v: number) => String(Math.round((v / scale()) * 100) / 100);
  return (
    <Show
      when={kind() !== "bool"}
      fallback={
        <select
          data-ui="select"
          aria-label={t("smart.value")}
          value={String(p.rule.value)}
          onChange={(e) => p.onChange(e.currentTarget.value === "true")}
        >
          <option value="true">{t("smart.yes")}</option>
          <option value="false">{t("smart.no")}</option>
        </select>
      }
    >
      <Show
        when={p.rule.op === "between" && Array.isArray(p.rule.value)}
        fallback={
          <input
            data-ui="input"
            type={kind() === "text" ? "text" : "number"}
            aria-label={t("smart.value")}
            value={
              typeof p.rule.value === "number" ? show(p.rule.value) : String(p.rule.value ?? "")
            }
            onInput={(e) =>
              p.onChange(kind() === "text" ? e.currentTarget.value : num(e.currentTarget.value))
            }
          />
        }
      >
        <span data-ui="smart-range">
          <input
            data-ui="input"
            type="number"
            aria-label={t("smart.from")}
            value={show((p.rule.value as [number, number])[0])}
            onInput={(e) =>
              p.onChange([num(e.currentTarget.value), (p.rule.value as [number, number])[1]])
            }
          />
          <input
            data-ui="input"
            type="number"
            aria-label={t("smart.to")}
            value={show((p.rule.value as [number, number])[1])}
            onInput={(e) =>
              p.onChange([(p.rule.value as [number, number])[0], num(e.currentTarget.value)])
            }
          />
        </span>
      </Show>
      <Show when={p.rule.field === "duration_ms"}>
        <span data-ui="smart-unit">{t("smart.minutes")}</span>
      </Show>
      <Show when={kind() === "date"}>
        <span data-ui="smart-unit">{t("smart.days")}</span>
      </Show>
    </Show>
  );
}

export default function SmartPlaylistEditor(p: {
  open: boolean;
  onClose: () => void;
  /** Editing an existing smart playlist (otherwise a new one is created). */
  playlistId?: string;
  initial?: SmartRules;
}) {
  const navigate = useNavigate();
  const [name, setName] = createSignal(t("smart.defaultName"));
  const [rules, setRules] = createStore<SmartRules>(
    p.initial ?? {
      match: "all",
      rules: [{ field: "liked", op: "is", value: true }],
      sort: null,
      limit: null,
    },
  );
  const [count, setCount] = createSignal<number | null>(null);
  const [saving, setSaving] = createSignal(false);

  // Live preview, debounced.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  onCleanup(() => clearTimeout(timer));
  createEffect(
    on(
      () => JSON.stringify(rules),
      () => {
        clearTimeout(timer);
        const snapshot = structuredClone(unwrap(rules));
        if (!isComplete(snapshot)) {
          setCount(null);
          return;
        }
        const mine = ++seq;
        timer = setTimeout(async () => {
          const n = await ipc.libSmartPreview(snapshot).catch(() => null);
          if (mine === seq) setCount(n);
        }, 300);
      },
    ),
  );

  const setField = (i: number, field: Field) =>
    setRules(
      produce((r) => {
        const op = OPS[kindOf(field)][0];
        r.rules[i] = { field, op, value: defaultValue(field, op) };
      }),
    );
  const setOp = (i: number, op: Op) =>
    setRules(
      produce((r) => {
        const rule = r.rules[i];
        const wasRange = rule.op === "between";
        rule.op = op;
        if (wasRange !== (op === "between")) rule.value = defaultValue(rule.field, op);
      }),
    );

  const save = async () => {
    const snapshot = structuredClone(unwrap(rules));
    setSaving(true);
    try {
      if (p.playlistId) {
        await ipc.libSmartUpdate(p.playlistId, snapshot);
      } else {
        const id = await ipc.libSmartCreate(name().trim() || t("smart.defaultName"), snapshot);
        navigate(`/playlist/${id}`);
      }
      p.onClose();
    } catch {
      showToast(t("smart.invalid"), "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dynamic
      component={slot("Dialog")}
      open={p.open}
      title={t(p.playlistId ? "smart.editTitle" : "smart.newTitle")}
      onClose={p.onClose}
    >
      <div data-ui="smart-editor">
        <Show when={!p.playlistId}>
          <label data-ui="field">
            <span data-ui="field-label">{t("smart.name")}</span>
            <input
              data-ui="input"
              type="text"
              value={name()}
              onInput={(e) => setName(e.currentTarget.value)}
            />
          </label>
        </Show>
        <label data-ui="field">
          <span data-ui="field-label">{t("smart.match")}</span>
          <select
            data-ui="select"
            value={rules.match}
            onChange={(e) => setRules("match", e.currentTarget.value as "all" | "any")}
          >
            <option value="all">{t("smart.matchAll")}</option>
            <option value="any">{t("smart.matchAny")}</option>
          </select>
        </label>
        <ul data-ui="smart-rules">
          <For each={rules.rules}>
            {(rule, i) => (
              <li data-ui="smart-rule">
                <select
                  data-ui="select"
                  aria-label={t("smart.field")}
                  value={rule.field}
                  onChange={(e) => setField(i(), e.currentTarget.value as Field)}
                >
                  <For each={FIELDS}>{(f) => <option value={f.id}>{t(f.label)}</option>}</For>
                </select>
                <select
                  data-ui="select"
                  aria-label={t("smart.op")}
                  value={rule.op}
                  onChange={(e) => setOp(i(), e.currentTarget.value as Op)}
                >
                  <For each={OPS[kindOf(rule.field)]}>
                    {(op) => <option value={op}>{t(`smart.op.${op}` as MessageKey)}</option>}
                  </For>
                </select>
                <ValueInput rule={rule} onChange={(v) => setRules("rules", i(), "value", v)} />
                <button
                  type="button"
                  data-ui="icon-button"
                  aria-label={t("smart.removeRule")}
                  title={t("smart.removeRule")}
                  onClick={() => setRules("rules", (list) => list.filter((_, j) => j !== i()))}
                >
                  ✕
                </button>
              </li>
            )}
          </For>
        </ul>
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          onClick={() =>
            setRules("rules", (list) => [
              ...list,
              { field: "artist", op: "contains", value: "" } satisfies Rule,
            ])
          }
        >
          {t("smart.addRule")}
        </Dynamic>
        <div data-ui="smart-row">
          <label data-ui="field">
            <span data-ui="field-label">{t("smart.sort")}</span>
            <select
              data-ui="select"
              value={rules.sort?.field ?? ""}
              onChange={(e) => {
                const f = e.currentTarget.value as Field | "";
                setRules("sort", f ? { field: f, dir: rules.sort?.dir ?? "desc" } : null);
              }}
            >
              <option value="">{t("smart.sortDefault")}</option>
              <For each={FIELDS}>{(f) => <option value={f.id}>{t(f.label)}</option>}</For>
            </select>
          </label>
          <Show when={rules.sort}>
            {(s) => (
              <label data-ui="field">
                <span data-ui="field-label">{t("smart.dir")}</span>
                <select
                  data-ui="select"
                  value={s().dir}
                  onChange={(e) => setRules("sort", "dir", e.currentTarget.value as "asc" | "desc")}
                >
                  <option value="desc">{t("smart.desc")}</option>
                  <option value="asc">{t("smart.asc")}</option>
                </select>
              </label>
            )}
          </Show>
          <label data-ui="field">
            <span data-ui="field-label">{t("smart.limit")}</span>
            <input
              data-ui="input"
              type="number"
              min="1"
              placeholder={t("smart.noLimit")}
              value={rules.limit ?? ""}
              onInput={(e) => {
                const n = Math.floor(Number(e.currentTarget.value));
                setRules("limit", n > 0 ? n : null);
              }}
            />
          </label>
        </div>
        <p data-ui="smart-preview" aria-live="polite">
          {count() == null
            ? t("smart.previewIncomplete")
            : t("page.songs", { count: count() ?? 0 })}
        </p>
        <div data-ui="dialog-actions">
          <Dynamic component={slot("Button")} variant="ghost" onClick={p.onClose}>
            {t("common.cancel")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={saving() || count() == null}
            onClick={() => void save()}
          >
            {t(p.playlistId ? "common.save" : "smart.create")}
          </Dynamic>
        </div>
      </div>
    </Dynamic>
  );
}
