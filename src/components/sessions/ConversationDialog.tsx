import { MessageSquareText, Search, Wrench } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { dateLocale, useT } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { Conversation, ConversationTurn, ProviderId } from "../../lib/types";
import { cn } from "../../lib/utils";
import { Button, Dialog, Input, Spinner } from "../ui";

export type ConversationTarget =
  | { sessionId: string }
  | { provider: ProviderId; providerSessionId: string };

const TOOLS_SHOWN = 6;

function when(at: string | null): string | null {
  if (!at) return null;
  const d = new Date(at);
  return Number.isNaN(d.getTime()) ? null : d.toLocaleString(dateLocale(), { dateStyle: "short", timeStyle: "short" });
}

function TurnView({ turn, last, query }: { turn: ConversationTurn; last: boolean; query: string }) {
  const t = useT();
  const [allTools, setAllTools] = useState(false);
  const tools = allTools ? turn.tools : turn.tools.slice(0, TOOLS_SHOWN);
  const mark = (text: string) => {
    if (!query) return text;
    const i = text.toLowerCase().indexOf(query);
    if (i < 0) return text;
    return (
      <>
        {text.slice(0, i)}
        <mark className="rounded-sm bg-accent/40 text-fg">{text.slice(i, i + query.length)}</mark>
        {text.slice(i + query.length)}
      </>
    );
  };
  return (
    <li className={cn("space-y-2 rounded-lg border p-3", last ? "border-accent/50" : "border-border")} data-last={last || undefined}>
      <div className="flex items-center gap-2 text-[10px] uppercase tracking-wider text-fg-subtle">
        <span>{t("sessions.conv.you")}</span>
        {when(turn.at) && <span className="normal-case tracking-normal">· {when(turn.at)}</span>}
        {last && <span className="ml-auto rounded bg-accent-soft px-1.5 py-px normal-case tracking-normal text-accent">{t("sessions.conv.latest")}</span>}
      </div>
      <div className="selectable whitespace-pre-wrap break-words text-[13px] text-fg">
        {turn.prompt ? mark(turn.prompt) : <span className="text-fg-subtle">{t("sessions.conv.noPrompt")}</span>}
      </div>
      {turn.tools.length > 0 && (
        <ul className="space-y-0.5 border-l-2 border-border pl-2">
          {tools.map((x, i) => (
            <li key={i} className="flex items-center gap-1.5 truncate font-mono text-[11px] text-fg-muted" title={x}>
              <Wrench className="size-3 shrink-0 text-fg-subtle" /> <span className="truncate">{mark(x)}</span>
            </li>
          ))}
          {turn.tools.length > TOOLS_SHOWN && (
            <li>
              <button className="text-[11px] text-accent hover:underline" onClick={() => setAllTools((v) => !v)}>
                {allTools ? t("sessions.conv.fewerTools") : t("sessions.conv.moreTools", { n: turn.tools.length - TOOLS_SHOWN })}
              </button>
            </li>
          )}
        </ul>
      )}
      {turn.answer && (
        <div>
          <div className="mb-1 text-[10px] uppercase tracking-wider text-fg-subtle">{t("sessions.conv.agent")}</div>
          <div className="selectable whitespace-pre-wrap break-words rounded bg-bg p-2 text-[12px] text-fg-muted">{mark(turn.answer)}</div>
        </div>
      )}
    </li>
  );
}

/**
 * A session's conversation: prompts, tools used and answers, newest at the bottom (shown first),
 * with a search. Measured from documented events, or the whole Claude Code conversation from its
 * transcript file (estimated: its format is not documented).
 */
export function ConversationDialog({ target, title, onClose }: { target: ConversationTarget; title: string; onClose: () => void }) {
  const t = useT();
  const external = "providerSessionId" in target;
  const [full, setFull] = useState(external);
  const [data, setData] = useState<Conversation | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const listRef = useRef<HTMLUListElement>(null);

  useEffect(() => {
    setData(null);
    setError(null);
    const load = "sessionId" in target ? api.sessionConversation(target.sessionId, full) : api.externalConversation(target.provider, target.providerSessionId);
    load.then(
      (c) => {
        // Nothing seen here yet (e.g. a copy of a conversation started elsewhere): its whole
        // history is what tells where one was.
        if (!full && c.turns.length === 0 && c.transcriptAvailable) setFull(true);
        else setData(c);
      },
      (e) => setError(errorMessage(e)),
    );
  }, [full]); // eslint-disable-line react-hooks/exhaustive-deps

  // Where one was: the latest turn.
  useEffect(() => {
    listRef.current?.querySelector("[data-last]")?.scrollIntoView?.({ block: "start" });
  }, [data]);

  const q = query.trim().toLowerCase();
  const turns = useMemo(() => {
    const all = data?.turns ?? [];
    if (!q) return all;
    return all.filter((x) => [x.prompt, x.answer, ...x.tools].some((s) => s?.toLowerCase().includes(q)));
  }, [data, q]);
  const lastIndex = (data?.turns.length ?? 0) - 1;

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("sessions.conv.title", { name: title })}
      width="max-w-3xl"
      description={
        data && (
          <span className="flex flex-wrap items-center gap-2">
            <span className={cn("rounded px-1.5 py-px text-[11px]", data.measured ? "bg-accent-soft text-accent" : "bg-warning/15 text-warning")}>
              {data.measured ? t("sessions.conv.measured") : t("sessions.conv.estimated")}
            </span>
            <span>{data.measured ? t("sessions.conv.measuredHint") : t("sessions.conv.estimatedHint")}</span>
          </span>
        )
      }
      footer={
        !external && data && (data.transcriptAvailable || !data.measured) ? (
          <Button variant="secondary" onClick={() => setFull((f) => !f)}>
            <MessageSquareText /> {full ? t("sessions.conv.showMeasured") : t("sessions.conv.showFull")}
          </Button>
        ) : undefined
      }
    >
      <div className="space-y-3">
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-fg-subtle" />
          <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("sessions.conv.search")} aria-label={t("sessions.conv.search")} className="pl-8" />
        </div>
        {error && <p className="text-xs text-danger">{error}</p>}
        {!data && !error && (
          <div className="flex justify-center py-8">
            <Spinner />
          </div>
        )}
        {data && data.truncated && <p className="text-[11px] text-fg-subtle">{t("sessions.conv.truncated")}</p>}
        {data && data.turns.length === 0 && (
          <p className="py-6 text-center text-xs text-fg-subtle">
            {data.measured && data.transcriptAvailable ? t("sessions.conv.emptyMeasuredFull") : t("sessions.conv.empty")}
          </p>
        )}
        {data && data.turns.length > 0 && q && <p className="text-[11px] text-fg-subtle">{t("sessions.conv.found", { n: turns.length })}</p>}
        <ul ref={listRef} className="space-y-2">
          {turns.map((turn) => {
            const i = data!.turns.indexOf(turn);
            return <TurnView key={i} turn={turn} last={i === lastIndex} query={q} />;
          })}
        </ul>
      </div>
    </Dialog>
  );
}
