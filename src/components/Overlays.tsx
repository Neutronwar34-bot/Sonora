// Global overlays rendered by every shell: context menu and toasts.
import { For, Show } from "solid-js";
import { Dynamic, Portal } from "solid-js/web";
import { closeContextMenu, contextMenu, dismissToast, toasts } from "../stores/ui";
import { slot } from "../themes/registry";

export function ContextMenuHost() {
  return (
    <Show when={contextMenu()}>
      {(m) => (
        <Portal>
          <Dynamic
            component={slot("ContextMenu")}
            x={m().x}
            y={m().y}
            items={m().items.map(({ id, label, disabled, danger }) => ({
              id,
              label,
              disabled,
              danger,
            }))}
            onSelect={(id: string) =>
              m()
                .items.find((i) => i.id === id)
                ?.run()
            }
            onClose={closeContextMenu}
          />
        </Portal>
      )}
    </Show>
  );
}

export function Toasts() {
  return (
    <For each={toasts.list}>
      {(toast) => (
        <Dynamic
          component={slot("Toast")}
          kind={toast.kind}
          message={toast.message}
          onDismiss={() => dismissToast(toast.id)}
        />
      )}
    </For>
  );
}
