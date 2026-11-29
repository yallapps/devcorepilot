import { KeyRound, Pencil, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, isTauri } from "../lib/api";
import type { SecretInfo } from "../lib/types";
import { useT } from "../i18n";
import { useApp } from "../stores/app";
import { Button, ConfirmDialog, Dialog, IconButton, Input, Label, Select } from "./ui";

const NAME_RE = /^[A-Za-z_][A-Za-z0-9_]*$/;
/** Names that switch an agent CLI to API-key billing when present in its environment. */
const BILLING_NAMES = ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CODEX_API_KEY"];

/** Secrets that a session of `projectId` receives (project ones override global ones). */
export function secretsFor(all: SecretInfo[], projectId: string | null | undefined): SecretInfo[] {
  const out = new Map<string, SecretInfo>();
  for (const s of all) {
    if (s.projectId === null && !out.has(s.name)) out.set(s.name, s);
  }
  for (const s of all) if (projectId && s.projectId === projectId) out.set(s.name, s);
  return [...out.values()].sort((a, b) => a.name.localeCompare(b.name));
}

export function useSecrets() {
  const [secrets, setSecrets] = useState<SecretInfo[]>([]);
  const reload = useCallback(() => {
    if (isTauri) api.secretsList().then(setSecrets, () => {});
  }, []);
  useEffect(reload, [reload]);
  return [secrets, reload] as const;
}

function SecretDialog({
  initial,
  onClose,
  onSaved,
}: {
  initial: { projectId: string | null; name: string; note: string | null; replacing: boolean };
  onClose: () => void;
  onSaved: () => void;
}) {
  const t = useT();
  const { projects, toast } = useApp();
  const [projectId, setProjectId] = useState<string | null>(initial.projectId);
  const [name, setName] = useState(initial.name);
  const [value, setValue] = useState("");
  const [note, setNote] = useState(initial.note ?? "");
  const [busy, setBusy] = useState(false);
  const validName = NAME_RE.test(name.trim());
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={initial.replacing ? t("settings.secrets.replace", { name: initial.name }) : t("settings.secrets.new")}
      description={t("settings.secrets.dialogDescription")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>{t("common.cancel")}</Button>
          <Button
            variant="primary"
            loading={busy}
            disabled={!validName || !value}
            onClick={async () => {
              setBusy(true);
              try {
                await api.secretSave(projectId, name.trim(), value, note || undefined);
                setValue("");
                onSaved();
                onClose();
              } catch (e) {
                toast({ kind: "error", title: t("settings.secrets.saveFailed"), body: errorMessage(e) });
              } finally {
                setBusy(false);
              }
            }}
          >
            {t("settings.secrets.saveKeychain")}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div>
          <Label>{t("settings.secrets.availableTo")}</Label>
          <Select value={projectId ?? ""} disabled={initial.replacing} aria-label={t("settings.secrets.scope")} onChange={(e) => setProjectId(e.target.value || null)}>
            <option value="">{t("settings.secrets.allProjects")}</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>{p.name}</option>
            ))}
          </Select>
        </div>
        <div>
          <Label hint={t("settings.secrets.nameHint")}>{t("settings.secrets.name")}</Label>
          <Input value={name} disabled={initial.replacing} aria-label={t("settings.secrets.nameLabel")} placeholder={t("settings.secrets.namePlaceholder")} onChange={(e) => setName(e.target.value)} />
          {name && !validName && <p className="mt-1 text-[11px] text-danger">{t("settings.secrets.nameInvalid")}</p>}
          {BILLING_NAMES.includes(name.trim().toUpperCase()) && (
            <p className="mt-1 text-[11px] text-warning">
              {t("settings.secrets.billing")}
            </p>
          )}
        </div>
        <div>
          <Label>{t("settings.secrets.value")}</Label>
          <Input type="password" autoComplete="off" spellCheck={false} value={value} aria-label={t("settings.secrets.valueLabel")} onChange={(e) => setValue(e.target.value)} />
        </div>
        <div>
          <Label hint={t("settings.secrets.noteHint")}>{t("settings.secrets.note")}</Label>
          <Input value={note} aria-label={t("settings.secrets.note")} onChange={(e) => setNote(e.target.value)} />
        </div>
      </div>
    </Dialog>
  );
}

/**
 * Secret vault (A.8): values live in the OS keychain and are injected into the environment of the
 * sessions of their project (or of every project). Only names are listed.
 */
export function SecretsSettings() {
  const t = useT();
  const { projects, toast } = useApp();
  const [secrets, reload] = useSecrets();
  const [editing, setEditing] = useState<null | { projectId: string | null; name: string; note: string | null; replacing: boolean }>(null);
  const [removing, setRemoving] = useState<SecretInfo | null>(null);
  const projectName = (id: string | null) => (id ? projects.find((p) => p.id === id)?.name ?? t("settings.secrets.unknownProject") : t("settings.secrets.allProjects"));

  return (
    <div className="space-y-2">
      {secrets.length === 0 ? (
        <p className="px-1 text-xs text-fg-subtle">{t("settings.secrets.empty")}</p>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border" aria-label={t("settings.secrets.list")}>
          {secrets.map((s) => (
            <li key={s.id} className="flex items-center gap-3 px-3 py-2 text-xs">
              <KeyRound className="size-3.5 shrink-0 text-fg-subtle" />
              <div className="min-w-0 flex-1">
                <div className="font-mono text-[12px] text-fg">{s.name}</div>
                <div className="truncate text-fg-subtle">
                  {projectName(s.projectId)}
                  {s.note ? ` · ${s.note}` : ""} · {t("settings.secrets.valueHidden")}
                </div>
              </div>
              <IconButton label={t("settings.secrets.replace", { name: s.name })} onClick={() => setEditing({ projectId: s.projectId, name: s.name, note: s.note, replacing: true })}>
                <Pencil />
              </IconButton>
              <IconButton label={t("common.delete") + " " + s.name} onClick={() => setRemoving(s)}>
                <Trash2 />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      <Button size="sm" variant="secondary" onClick={() => setEditing({ projectId: null, name: "", note: null, replacing: false })}>
        <Plus /> {t("settings.secrets.add")}
      </Button>
      {editing && <SecretDialog initial={editing} onClose={() => setEditing(null)} onSaved={reload} />}
      <ConfirmDialog
        open={removing !== null}
        onOpenChange={(o) => !o && setRemoving(null)}
        title={t("settings.secrets.deleteTitle", { name: removing?.name ?? "" })}
        danger
        confirmLabel={t("common.delete")}
        body={t("settings.secrets.deleteBody")}
        onConfirm={async () => {
          try {
            await api.secretDelete(removing!.id);
            reload();
          } catch (e) {
            toast({ kind: "error", title: t("settings.secrets.deleteFailed"), body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}
