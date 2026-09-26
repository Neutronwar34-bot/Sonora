// Brief notice on first launch (docs/04-legal-y-riesgos.md): personal use,
// against YouTube's terms. Shown once; the acknowledgement is stored in SQLite.
import { createSignal, onMount } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { slot } from "../themes/registry";

const FLAG = "legal_ack";

export default function LegalNotice() {
  const [open, setOpen] = createSignal(false);
  onMount(() => {
    ipc
      .appFlagGet(FLAG)
      .then((v) => setOpen(!v))
      .catch(() => {});
  });
  const accept = () => {
    setOpen(false);
    void ipc.appFlagSet(FLAG, String(Date.now())).catch(() => {});
  };
  return (
    <Dynamic component={slot("Dialog")} title={t("legal.title")} open={open()} onClose={accept}>
      <p>{t("legal.body1")}</p>
      <p>{t("legal.body2")}</p>
      <div data-ui="dialog-actions">
        <Dynamic component={slot("Button")} variant="primary" onClick={accept}>
          {t("legal.accept")}
        </Dynamic>
      </div>
    </Dynamic>
  );
}
