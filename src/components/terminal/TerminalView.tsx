import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { Terminal, type ITheme } from "@xterm/xterm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ChevronDown, ChevronUp, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { copyText, pasteText, terminalClipboardAction } from "../../lib/clipboard";
import { dropHits, dropText } from "../../lib/fileDrop";
import { isTauri } from "../../lib/api";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { tr, useT } from "../../i18n";
import { useApp } from "../../stores/app";
import { Button, Input } from "../ui";
import { TERMINAL_FONT_SETTING, terminalFontStack } from "../../lib/fonts";

/** Loads the terminal font, then makes xterm measure it again (a change of value forces it). */
export function applyFontWhenLoaded(term: Terminal, fontFamily: string, fontSize: number, refit: () => void) {
  const fonts = typeof document !== "undefined" ? document.fonts : undefined;
  if (!fonts?.load) return;
  void fonts
    .load(`${fontSize}px ${fontFamily}`)
    .then(() => {
      if (term.options.fontFamily !== fontFamily) return; // changed meanwhile
      term.options.fontFamily = "monospace";
      term.options.fontFamily = fontFamily;
      refit();
    })
    .catch(() => {});
}

function themeFromCss(): ITheme {
  const css = getComputedStyle(document.documentElement);
  const v = (n: string) => css.getPropertyValue(n).trim();
  const light = document.documentElement.dataset.theme === "light";
  return {
    background: v("--term-bg"),
    foreground: v("--fg"),
    cursor: v("--accent"),
    cursorAccent: v("--term-bg"),
    selectionBackground: light ? "rgba(91,76,240,0.22)" : "rgba(123,108,255,0.32)",
    black: light ? "#1f2328" : "#1e1e1e",
    brightBlack: light ? "#57606a" : "#666666",
    red: "#f26d6d",
    brightRed: "#ff8a8a",
    green: light ? "#1a7f37" : "#3ecf8e",
    brightGreen: "#5fe0a5",
    yellow: light ? "#9a6700" : "#f5b544",
    brightYellow: "#ffd27a",
    blue: light ? "#0969da" : "#5aa9ff",
    brightBlue: "#86c1ff",
    magenta: light ? "#8250df" : "#b18cff",
    brightMagenta: "#cfb3ff",
    cyan: light ? "#1b7c83" : "#4fd1c5",
    brightCyan: "#7ee8de",
    white: light ? "#6e7781" : "#d4d4d4",
    brightWhite: light ? "#8c959f" : "#ffffff",
  };
}

interface Props {
  sessionId: string;
  live: boolean;
  focused?: boolean;
  onFocus?: () => void;
}

/** A real terminal bound to the session's PTY. Nothing here simulates output. */
export function TerminalView({ sessionId, live, focused, onFocus }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const searchRef = useRef<SearchAddon | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [query, setQuery] = useState("");
  const settings = useApp((s) => s.settings);
  const theme = useApp((s) => s.theme);
  const t = useT();
  const toast = useApp((s) => s.toast);
  const backendEpoch = useApp((s) => s.backendEpoch);
  const fontSize = Number(settings["terminal.fontSize"] ?? 13);
  const fontFamily = terminalFontStack(settings[TERMINAL_FONT_SETTING]);
  const scrollback = Number(settings["terminal.scrollback"] ?? 10000);

  // Create the xterm instance once per session.
  useEffect(() => {
    if (!host.current) return;
    const term = new Terminal({
      allowProposedApi: true,
      cursorBlink: true,
      fontFamily,
      fontSize,
      lineHeight: 1.2,
      scrollback,
      theme: themeFromCss(),
      macOptionIsMeta: true,
      rightClickSelectsWord: true,
    });
    const fit = new FitAddon();
    const search = new SearchAddon();
    term.loadAddon(fit);
    term.loadAddon(search);
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = "11";
    term.loadAddon(
      new WebLinksAddon((_e, uri) => {
        if (/^https?:\/\//i.test(uri)) void openUrl(uri).catch(() => {});
      }),
    );
    term.open(host.current);
    termRef.current = term;
    fitRef.current = fit;
    searchRef.current = search;
    // The built-in font (JetBrains Mono) is a web font: xterm measures its cells when it opens, so
    // re-apply the font once it is loaded, otherwise the terminal keeps the fallback font.
    applyFontWhenLoaded(term, fontFamily, fontSize, () => fit.fit());

    // Clipboard: Ctrl/Cmd+Shift+C / V everywhere; Ctrl+C copies only when there is a selection.
    term.attachCustomKeyEventHandler((e) => {
      const action = terminalClipboardAction(e, term.hasSelection());
      if (action !== "none") {
        // Block the WebView's native paste/copy too, otherwise text would be pasted twice
        // (once by us, once by xterm's own paste listener) or ^V sent to the agent.
        e.preventDefault();
        if (e.type === "keydown") {
          if (action === "copy") {
            void copyText(term.getSelection());
            term.clearSelection();
          } else {
            void pasteText().then((text) => {
              if (text) term.paste(text);
              // An image cannot travel as text: Claude Code reads it from the clipboard itself.
              else toast({ kind: "info", title: tr("layout.term.noTextToPaste"), body: tr("layout.term.imageHint") });
            });
          }
        }
        return false;
      }
      if (e.type !== "keydown") return true;
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && e.shiftKey && key === "f") {
        setSearchOpen(true);
        return false;
      }
      // Ctrl+K stays with the agent (kill line); Ctrl+Shift+K opens the command palette.
      if (mod && e.shiftKey && key === "k") {
        window.dispatchEvent(new Event("dcp:open-palette"));
        return false;
      }
      return true;
    });

    // Right click: copy the selection, or paste when nothing is selected (Windows Terminal behavior).
    const el = host.current;
    const onContextMenu = (ev: MouseEvent) => {
      ev.preventDefault();
      if (term.hasSelection()) {
        void copyText(term.getSelection());
        term.clearSelection();
      } else {
        void pasteText().then((t) => t && term.paste(t));
      }
    };
    el.addEventListener("contextmenu", onContextMenu);

    return () => {
      el.removeEventListener("contextmenu", onContextMenu);
      term.dispose();
      termRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sessionId]);

  // Files dropped from the file manager: their paths go to the prompt (a paste, no Enter).
  useEffect(() => {
    if (!isTauri || !live) return;
    let off: (() => void) | undefined;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((ev) => {
        const el = host.current;
        const p = ev.payload;
        if (!el || p.type === "leave") return setDragOver(false);
        const inside = dropHits(el, p.position);
        if (p.type !== "drop") return setDragOver(inside);
        setDragOver(false);
        const text = inside ? dropText(p.paths) : "";
        if (text && termRef.current) {
          termRef.current.paste(text);
          termRef.current.focus();
        }
      })
      .then((u) => (disposed ? u() : (off = u)), () => {});
    return () => {
      disposed = true;
      off?.();
    };
  }, [live, sessionId]);

  // Theme / font changes.
  useEffect(() => {
    const t = termRef.current;
    if (!t) return;
    t.options.theme = themeFromCss();
    t.options.fontSize = fontSize;
    t.options.fontFamily = fontFamily;
    fitRef.current?.fit();
    applyFontWhenLoaded(t, fontFamily, fontSize, () => fitRef.current?.fit());
  }, [theme, fontSize, fontFamily]);

  // Ended session opened in a fresh view: replay the output saved on disk (read-only).
  const hadLive = useRef(false);
  useEffect(() => {
    const term = termRef.current;
    if (!term || live || hadLive.current) return;
    let cancelled = false;
    api
      .sessionSavedScrollback(sessionId)
      .then((buf) => {
        if (cancelled || hadLive.current || buf.byteLength === 0) return;
        term.reset();
        term.write(new Uint8Array(buf));
        term.write(`\r\n\x1b[0m\x1b[2m[DevCorePilot] ${tr("layout.term.savedOutput")}\x1b[0m\r\n`);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [sessionId, live]);

  // Bind to the PTY while the session is live.
  useEffect(() => {
    const term = termRef.current;
    if (!term || !live) return;
    hadLive.current = true;
    let sub: number | null = null;
    let disposed = false;
    term.reset();
    api
      .terminalAttach(sessionId, (bytes) => term.write(bytes))
      .then((s) => {
        if (disposed) void api.terminalDetach(sessionId, s);
        else sub = s;
      })
      .catch((e) => term.writeln(`\r\n\x1b[31m[DevCorePilot] ${tr("layout.term.cannotAttach", { error: errorMessage(e) })}\x1b[0m`));
    const onData = term.onData((d) => {
      api.terminalWrite(sessionId, d).catch((e) => toast({ kind: "error", title: tr("layout.term.inputFailed"), body: errorMessage(e) }));
    });
    const onResize = term.onResize(({ cols, rows }) => {
      void api.terminalResize(sessionId, cols, rows).catch(() => {});
    });
    // Sync PTY size with the view right away.
    fitRef.current?.fit();
    void api.terminalResize(sessionId, term.cols, term.rows).catch(() => {});
    return () => {
      disposed = true;
      onData.dispose();
      onResize.dispose();
      if (sub != null) void api.terminalDetach(sessionId, sub).catch(() => {});
    };
  }, [sessionId, live, toast, backendEpoch]);

  // Fit on container resize.
  useEffect(() => {
    const el = host.current;
    if (!el) return;
    let raf = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        if (el.offsetWidth > 0 && el.offsetHeight > 0) fitRef.current?.fit();
      });
    });
    ro.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, []);

  useEffect(() => {
    if (focused) termRef.current?.focus();
  }, [focused]);

  const find = (dir: "next" | "prev") => {
    const s = searchRef.current;
    if (!s || !query) return;
    const opts = { caseSensitive: false, decorations: { matchOverviewRuler: "#f5b544", activeMatchColorOverviewRuler: "#7b6cff" } };
    if (dir === "next") s.findNext(query, opts);
    else s.findPrevious(query, opts);
  };

  return (
    <div className="relative h-full w-full bg-[var(--term-bg)]" onMouseDown={onFocus}>
      <div ref={host} className="h-full w-full" data-testid="terminal-host" />
      {dragOver && (
        <div className="pointer-events-none absolute inset-1 z-10 flex items-end justify-center rounded-md border-2 border-dashed border-accent/70 bg-accent/5 pb-4">
          <span className="rounded bg-panel px-2 py-1 text-xs text-accent shadow-panel">{t("layout.term.dropHere")}</span>
        </div>
      )}
      {searchOpen && (
        <div className="absolute right-3 top-2 z-10 flex items-center gap-1 rounded-md border border-border-strong bg-panel p-1 shadow-panel">
          <Input
            autoFocus
            value={query}
            placeholder={t("layout.term.searchOutput")}
            className="h-7 w-52"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") find(e.shiftKey ? "prev" : "next");
              if (e.key === "Escape") {
                setSearchOpen(false);
                searchRef.current?.clearDecorations();
                termRef.current?.focus();
              }
            }}
          />
          <Button size="icon-sm" variant="ghost" aria-label={t("layout.term.prev")} onClick={() => find("prev")}>
            <ChevronUp />
          </Button>
          <Button size="icon-sm" variant="ghost" aria-label={t("layout.term.next")} onClick={() => find("next")}>
            <ChevronDown />
          </Button>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={t("layout.term.closeSearch")}
            onClick={() => {
              setSearchOpen(false);
              searchRef.current?.clearDecorations();
            }}
          >
            <X />
          </Button>
        </div>
      )}
    </div>
  );
}
