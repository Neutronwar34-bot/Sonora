// A small single-series column chart (listens per hour, per weekday). One
// color (the theme accent) since there is one series; columns at most 24 px
// wide with a 4 px rounded top on a hairline baseline; a tooltip per column
// on hover or focus; the same numbers in a table for screen readers.
import { createSignal, For, Show } from "solid-js";

export interface ColumnChartProps {
  label: string;
  /** Category names, one per value (e.g. "20:00", "Monday"). */
  names: string[];
  /** Short tick labels under the columns (empty string: no tick). */
  ticks: string[];
  values: number[];
  /** Tooltip text for one column. */
  describe: (name: string, value: number) => string;
}

export default function ColumnChart(p: ColumnChartProps) {
  const [hover, setHover] = createSignal<number | null>(null);
  const max = () => Math.max(1, ...p.values);
  return (
    <figure data-ui="column-chart">
      <figcaption data-ui="chart-title">{p.label}</figcaption>
      <div data-ui="chart-plot" aria-hidden="true">
        <For each={p.values}>
          {(v, i) => (
            <div
              data-ui="chart-column"
              data-active={hover() === i() || undefined}
              onPointerEnter={() => setHover(i())}
              onPointerLeave={() => setHover(null)}
            >
              <div data-ui="chart-bar" style={{ height: `${(v / max()) * 100}%` }} />
              <Show when={hover() === i()}>
                <div data-ui="chart-tooltip">{p.describe(p.names[i()] ?? "", v)}</div>
              </Show>
            </div>
          )}
        </For>
      </div>
      <div data-ui="chart-ticks" aria-hidden="true">
        <For each={p.ticks}>{(tick) => <span>{tick}</span>}</For>
      </div>
      <table class="visually-hidden">
        <caption>{p.label}</caption>
        <tbody>
          <For each={p.values}>
            {(v, i) => (
              <tr>
                <th scope="row">{p.names[i()]}</th>
                <td>{v}</td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </figure>
  );
}
