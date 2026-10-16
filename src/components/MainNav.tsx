import { A } from "@solidjs/router";
import { For } from "solid-js";
import { t } from "../i18n";
import { NAV_ITEMS } from "../routes";
import { Icon } from "./Icon";
import SidebarPlaylists from "./SidebarPlaylists";

export default function MainNav() {
  return (
    <>
      <ul data-ui="nav-list" aria-label={t("nav.main")}>
        <For each={NAV_ITEMS}>
          {(item) => (
            <li>
              <A href={item.href} end={item.href === "/"} data-ui="nav-item" data-icon={item.icon}>
                {/* Hidden unless the theme shows icons in its navigation. */}
                <span data-ui="nav-icon" aria-hidden="true">
                  <Icon name={item.icon} size={24} />
                </span>
                {t(item.key)}
              </A>
            </li>
          )}
        </For>
      </ul>
      <SidebarPlaylists />
    </>
  );
}
