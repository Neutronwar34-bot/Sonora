// "Restaurar me gusta en Spotify": gives back the liked songs a sync bug
// removed there (2026-10-04). Only adds; songs Spotify still has are left
// alone. Progress in the likes import window.
import { createSignal, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { isAndroid } from "../lib/platform";
import { settings } from "../stores/settings";
import { slot } from "../themes/registry";
import LikesImportDialog from "./LikesImportDialog";

export default function RestoreLikesButton() {
  const [open, setOpen] = createSignal(false);
  const connected = () => !isAndroid && !!settings.value?.accounts.spotify_user;
  return (
    <Show when={connected()}>
      <Dynamic component={slot("Button")} onClick={() => setOpen(true)}>
        {t("likesRestore.button")}
      </Dynamic>
      <Show when={open()}>
        <LikesImportDialog mode="restore" onClose={() => setOpen(false)} />
      </Show>
    </Show>
  );
}
