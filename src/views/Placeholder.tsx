import { useParams } from "@solidjs/router";
import { Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { type MessageKey, t } from "../i18n";
import { slot } from "../themes/registry";

/** Empty view with its title, used until each view is implemented. */
export function placeholderView(titleKey: MessageKey) {
  return function PlaceholderView() {
    const params = useParams();
    return (
      <section data-ui="view" data-view={titleKey}>
        <Dynamic component={slot("PageTitle")} text={t(titleKey)} />
        <Show when={params.id}>
          <p data-ui="page-subtitle">{params.id}</p>
        </Show>
      </section>
    );
  };
}
