import { ShieldCheck } from "lucide-react";
import { useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { AiMemoryStatus } from "../../lib/types";
import { useT } from "../../i18n";
import { useApp } from "../../stores/app";
import { Button, Dialog } from "../ui";

/**
 * Explicit consent for AI memory. Nothing is summarized before the user accepts these terms;
 * turning the feature off withdraws consent (it is asked again next time).
 */
export function MemoryConsentDialog({
  open,
  onOpenChange,
  onEnabled,
}: {
  open: boolean;
  onOpenChange: (o: boolean) => void;
  onEnabled: (s: AiMemoryStatus) => void;
}) {
  const t = useT();
  const toast = useApp((s) => s.toast);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("layout.consent.title")}
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>{t("layout.consent.notNow")}</Button>
          <Button
            variant="primary"
            loading={busy}
            onClick={async () => {
              setBusy(true);
              try {
                onEnabled(await api.aiMemorySetEnabled(true, true));
                onOpenChange(false);
              } catch (e) {
                toast({ kind: "error", title: t("layout.consent.failed"), body: errorMessage(e) });
              } finally {
                setBusy(false);
              }
            }}
          >
            <ShieldCheck /> {t("layout.consent.agree")}
          </Button>
        </>
      }
    >
      <div className="space-y-2 text-[13px] text-fg-muted">
        <p>
          {t("layout.consent.p1Before")}<b className="text-fg">{t("layout.consent.p1Bold")}</b>{t("layout.consent.p1After")}
        </p>
        <ul className="list-disc space-y-1 pl-5">
          <li><b className="text-fg">{t("layout.consent.l1Bold")}</b>{t("layout.consent.l1Rest")}</li>
          <li>{t("layout.consent.l2")}</li>
          <li>{t("layout.consent.l3Before")}<b className="text-fg">{t("layout.consent.l3Bold")}</b>{t("layout.consent.l3After")}</li>
          <li>{t("layout.consent.l4")}</li>
          <li>{t("layout.consent.l5")}</li>
        </ul>
      </div>
    </Dialog>
  );
}
