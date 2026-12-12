// Files dropped on a terminal (point 4): their paths are inserted at the prompt, as a paste —
// never followed by Enter. Claude Code reads an image from its path.

/**
 * A path as typed in a prompt: quoted when it holds spaces or quotes, never escaped (a backslash is
 * a Windows separator). A path holding a double quote (not possible on Windows) gets single quotes.
 */
export function quotePath(p: string): string {
  if (!/[\s"'`&()^;]/.test(p)) return p;
  return p.includes('"') && !p.includes("'") ? `'${p}'` : `"${p}"`;
}

/** Text inserted for dropped files, followed by a space so the user can keep typing. */
export function dropText(paths: string[]): string {
  const clean = paths.filter((p) => p.trim().length > 0);
  return clean.length === 0 ? "" : clean.map(quotePath).join(" ") + " ";
}

/** Whether a drop position (physical pixels, relative to the webview) falls inside an element. */
export function dropHits(el: Element, position: { x: number; y: number }, scale = window.devicePixelRatio || 1): boolean {
  const r = el.getBoundingClientRect();
  const x = position.x / scale;
  const y = position.y / scale;
  return x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
}
