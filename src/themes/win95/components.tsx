// Win95 slot overrides (docs/themes/08-win95.md): original pixel icons for
// the desktop, taskbar and title bars (16 px grid, drawn crisp at 16 or 32 px).
import { Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { baseSlots } from "../../components/base";
import type { SlotComponents, SlotProps } from "../contracts";
import { ICONS, runs } from "./icons";

function ShellIcon(p: SlotProps["ShellIcon"]) {
  const bitmap = () => ICONS[p.name];
  return (
    <Show
      when={bitmap()}
      fallback={<Dynamic component={baseSlots.ShellIcon} name={p.name} size={p.size} />}
    >
      {(b) => (
        <svg
          data-ui="icon"
          data-pixel
          width={p.size}
          height={p.size}
          viewBox="0 0 16 16"
          shape-rendering="crispEdges"
          aria-hidden="true"
        >
          {runs(b()).map(([x, y, w, fill]) => (
            <rect x={x} y={y} width={w} height={1} fill={fill} />
          ))}
        </svg>
      )}
    </Show>
  );
}

const slots: Partial<SlotComponents> = { ShellIcon };

export default slots;
