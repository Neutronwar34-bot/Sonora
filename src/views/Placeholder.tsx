import { useParams } from "@solidjs/router";
import { Show } from "solid-js";
import { type MessageKey, t } from "../i18n";

/** Empty view with its title, used until each view is implemented. */
export function placeholderView(titleKey: MessageKey) {
  return function PlaceholderView() {
    const params = useParams();
    return (
      <section data-ui="view" data-view={titleKey}>
        <h1 data-ui="page-title">{t(titleKey)}</h1>
        <Show when={params.id}>
          <p data-ui="page-subtitle">{params.id}</p>
        </Show>
      </section>
    );
  };
}
