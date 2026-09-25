// Error state for catalog pages that failed to load, with a retry button.
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { slot } from "../themes/registry";

export function LoadError(p: { title: string; onRetry: () => void }) {
  return (
    <>
      <h1 class="visually-hidden">{p.title}</h1>
      <Dynamic
        component={slot("EmptyState")}
        title={t("errors.loadTitle")}
        message={t("errors.loadMessage")}
      >
        <Dynamic component={slot("Button")} variant="primary" onClick={p.onRetry}>
          {t("common.retry")}
        </Dynamic>
      </Dynamic>
    </>
  );
}

/** Loading state for catalog pages (keeps a page heading for screen readers). */
export function LoadingPage(p: { title: string }) {
  return (
    <>
      <h1 class="visually-hidden">{p.title}</h1>
      <Dynamic component={slot("Loading")} label={t("common.loading")} />
    </>
  );
}
