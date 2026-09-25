// Multi-selection rules for track lists (pure, theme-independent):
// click selects one, Ctrl/Cmd toggles, Shift selects a range from the anchor.

export interface SelectionState {
  selected: ReadonlySet<number>;
  anchor: number | null;
  focus: number | null;
}

export const emptySelection: SelectionState = { selected: new Set(), anchor: null, focus: null };

export interface Modifiers {
  ctrl?: boolean;
  shift?: boolean;
}

function range(a: number, b: number): number[] {
  const [lo, hi] = a <= b ? [a, b] : [b, a];
  return Array.from({ length: hi - lo + 1 }, (_, i) => lo + i);
}

export function clickRow(
  state: SelectionState,
  index: number,
  mods: Modifiers = {},
): SelectionState {
  if (mods.shift && state.anchor != null) {
    const base = mods.ctrl ? new Set(state.selected) : new Set<number>();
    for (const i of range(state.anchor, index)) base.add(i);
    return { selected: base, anchor: state.anchor, focus: index };
  }
  if (mods.ctrl) {
    const next = new Set(state.selected);
    if (next.has(index)) next.delete(index);
    else next.add(index);
    return { selected: next, anchor: index, focus: index };
  }
  return { selected: new Set([index]), anchor: index, focus: index };
}

export function selectAll(count: number): SelectionState {
  return {
    selected: new Set(Array.from({ length: count }, (_, i) => i)),
    anchor: 0,
    focus: count > 0 ? count - 1 : null,
  };
}

/** Arrow-key movement; Shift extends the selection from the anchor. */
export function moveFocus(
  state: SelectionState,
  delta: number,
  count: number,
  shift = false,
): SelectionState {
  if (count === 0) return state;
  const from = state.focus ?? (delta > 0 ? -1 : count);
  const to = Math.max(0, Math.min(count - 1, from + delta));
  if (shift) {
    const anchor = state.anchor ?? to;
    return { selected: new Set(range(anchor, to)), anchor, focus: to };
  }
  return { selected: new Set([to]), anchor: to, focus: to };
}

/** Selected indices in ascending order (what "play next" / drag should use). */
export function selectedIndices(state: SelectionState): number[] {
  return [...state.selected].sort((a, b) => a - b);
}
