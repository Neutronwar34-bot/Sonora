// Device picker for Connect (T5.0): shown when other devices of the account
// are online. Picks which device the player controls and moves playback.
import { t } from "../i18n";
import type { ConnectDevice } from "../ipc";
import {
  activeRemote,
  deviceName,
  devices,
  localActive,
  pickRemote,
  transferHere,
  transferTo,
} from "../stores/connect";
import { activeTv, controlTv, screens, sendToTv, setPairing } from "../stores/tv";
import { type MenuItem, openContextMenu } from "../stores/ui";
import { Icon } from "./Icon";

function label(d: ConnectDevice): string {
  const icon = d.kind === "mobile" ? "📱" : "💻";
  const what = d.track ? ` · ${d.playing ? "▶ " : ""}${d.track.title}` : "";
  return `${icon} ${d.name}${what}`;
}

export function openDeviceMenu(e: MouseEvent | { x: number; y: number }) {
  const remote = activeRemote();
  const here = `${t("connect.thisDevice")}${deviceName() ? ` (${deviceName()})` : ""}`;
  const items: MenuItem[] = [
    {
      id: "here",
      label: `${remote ? "" : "✓ "}${here}`,
      disabled: !remote,
      run: () => {
        if (remote) void transferHere(remote);
      },
    },
  ];
  for (const d of devices()) {
    items.push({
      id: `dev-${d.id}`,
      label: `${remote?.id === d.id ? "✓ " : ""}${label(d)}`,
      // Something plays here: move it there. Otherwise control that device.
      run: () => (localActive() ? void transferTo(d) : pickRemote(d.id)),
    });
  }
  if (remote) {
    items.push({
      id: "play-here",
      label: t("connect.playHere"),
      run: () => void transferHere(remote),
    });
  }
  // YouTube on the TV: paired TVs, then "Link a TV".
  const tv = activeTv();
  for (const s of screens()) {
    items.push({
      id: `tv-${s.id}`,
      label: `${tv?.id === s.id ? "✓ " : ""}📺 ${s.name}`,
      run: () => void sendToTv(s),
    });
  }
  if (tv) {
    items.push({ id: "tv-stop", label: t("tv.stop"), run: () => void controlTv("stop") });
  }
  items.push({ id: "tv-pair", label: t("tv.pairMenu"), run: () => setPairing(true) });
  openContextMenu(e, items);
}

/** Player bar button: other devices of the account and TVs (always there:
 *  it's where a TV is linked). */
export default function ConnectButton() {
  return (
    <button
      type="button"
      data-ui="icon-button"
      aria-pressed={activeRemote() != null || activeTv() != null}
      aria-label={t("connect.devices")}
      title={t("connect.devices")}
      onClick={(e) => openDeviceMenu(e)}
    >
      <Icon name="devices" />
    </button>
  );
}
