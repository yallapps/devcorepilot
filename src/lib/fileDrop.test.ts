import { describe, expect, it } from "vitest";
import { dropHits, dropText, quotePath } from "./fileDrop";

describe("file drop on a terminal", () => {
  it("inserts the paths, quoted when needed, then a space — never a line break", () => {
    expect(quotePath("C:/Dev/app/shot.png")).toBe("C:/Dev/app/shot.png");
    expect(quotePath("C:/Users/me/My Pictures/a b.png")).toBe('"C:/Users/me/My Pictures/a b.png"');
    expect(quotePath("C:\\Users\\me\\a b.png")).toBe('"C:\\Users\\me\\a b.png"');
    expect(quotePath('/tmp/say "hi".png')).toBe(`'/tmp/say "hi".png'`);
    expect(dropText(["C:/a.png", "C:/x y/b.txt"])).toBe('C:/a.png "C:/x y/b.txt" ');
    expect(dropText(["", "  "])).toBe("");
    expect(dropText(["C:/a.png"])).not.toMatch(/[\r\n]/);
  });

  it("hits only the terminal under the cursor, in CSS pixels", () => {
    const el = { getBoundingClientRect: () => ({ left: 100, right: 300, top: 50, bottom: 250 }) } as Element;
    expect(dropHits(el, { x: 300, y: 200 }, 2)).toBe(true); // (150, 100) CSS px
    expect(dropHits(el, { x: 100, y: 200 }, 2)).toBe(false); // (50, 100) CSS px
    expect(dropHits(el, { x: 299, y: 249 }, 1)).toBe(true);
  });
});
