import { describe, expect, it } from "vitest";

import * as ops from "./text-ops";

const state = (marked: string): ops.Edit => {
  const start = marked.indexOf("|");
  const rest = marked.slice(start + 1);
  const second = rest.indexOf("|");
  const value = marked.replaceAll("|", "");

  return { value, start, end: second === -1 ? start : start + second };
};

const show = ({ value, start, end }: ops.Edit): string =>
  start === end
    ? `${value.slice(0, start)}|${value.slice(start)}`
    : `${value.slice(0, start)}|${value.slice(start, end)}|${value.slice(end)}`;

describe("inline markers", () => {
  it("wraps the selection and toggles back", () => {
    const bold = ops.toggleInline(state("ein |Wort| hier"), "**", "fett");

    expect(show(bold)).toBe("ein **|Wort|** hier");
    expect(show(ops.toggleInline(bold, "**", "fett"))).toBe("ein |Wort| hier");
  });

  it("inserts and selects a placeholder without selection", () => {
    expect(show(ops.toggleInline(state("a |b"), "~~", "Text"))).toBe("a ~~|Text|~~b");
  });

  it("makes inline code within a line and a block across lines", () => {
    expect(show(ops.toggleCode(state("x |y| z")))).toBe("x `|y|` z");
    expect(show(ops.toggleCode(state("|a\nb|")))).toBe("~~~\n|a\nb|\n~~~");
  });
});

describe("line prefixes", () => {
  it("prefixes every selected line and removes them again", () => {
    const quoted = ops.toggleQuote(state("|eins\nzwei|"));

    expect(quoted.value).toBe("> eins\n> zwei");
    expect(ops.toggleQuote(quoted).value).toBe("eins\nzwei");
  });

  it("numbers lists and keeps a blank line before a block after text", () => {
    expect(ops.toggleNumberedList(state("Text\n|a\nb|")).value).toBe("Text\n\n1. a\n2. b");
  });
});

describe("code blocks", () => {
  it("fences the selection with a language and removes the fences again", () => {
    const fenced = ops.toggleCodeBlock(state("vorher\n\n|let a = 1;|"), "js");

    expect(show(fenced)).toBe("vorher\n\n~~~js\n|let a = 1;|\n~~~");
    expect(ops.toggleCodeBlock(fenced).value).toBe("vorher\n\nlet a = 1;");
  });
});

describe("links", () => {
  it("escapes link text and target", () => {
    expect(ops.insertLink(state("|x|"), "Doku [neu]", "https://example.org/a (b)").value).toBe(
      "[Doku \\[neu\\]](https://example.org/a%20%28b%29)",
    );
  });

  it("makes a link of the selected text when a URL is pasted", () => {
    expect(ops.linkFromPaste(state("siehe |Doku| hier"), " https://example.org/a ")?.value).toBe(
      "siehe [Doku](https://example.org/a) hier",
    );
    expect(ops.linkFromPaste(state("siehe |"), "https://example.org")).toBeNull();
  });
});

describe("writing position", () => {
  it("is behind the greeting or before the quote", () => {
    expect(ops.writingPosition("Hallo Rolf,\n\n> Zitat")).toBe(12);
    expect(ops.writingPosition("> Zitat\n\nGruß")).toBe(0);
  });
});

describe("list continuation", () => {
  it("continues bullet and numbered items", () => {
    expect(show(ops.continueBlock(state("- eins|")) as ops.Edit)).toBe("- eins\n- |");
    expect(show(ops.continueBlock(state("  3. drei|")) as ops.Edit)).toBe("  3. drei\n  4. |");
  });

  it("ends the list on an empty item and leaves quotes alone", () => {
    expect(show(ops.continueBlock(state("- eins\n- |")) as ops.Edit)).toBe("- eins\n|");
    expect(ops.continueBlock(state("> Zitat|"))).toBeNull();
  });
});

describe("quoting a selection", () => {
  it("replaces the prefilled quote", () => {
    const content = "Hallo Rolf,\n\n> erste Zeile\n> zweite\n\nGruß";

    expect(ops.replaceQuote(content, " nur das \nund das ")).toBe(
      "Hallo Rolf,\n\n> nur das \n> und das\n\nGruß",
    );
  });

  it("adds a quote behind the greeting when there was none", () => {
    expect(ops.replaceQuote("Hallo Rolf,\n\n\nGruß", "das")).toBe("Hallo Rolf,\n> das\n\n\nGruß");
  });
});

describe("images", () => {
  it("links the medium version to the original", () => {
    expect(show(ops.insertImage(state("a|b"), "/images/x.png", "Ein Bild", ""))).toBe(
      "a|[![Ein Bild](/images/x.png?size=medium)](/images/x.png)|b",
    );
  });

  it("uses the original of an SVG", () => {
    expect(ops.insertImage(state("|"), "/images/x.SVG", "Grafik", "").value).toBe(
      "[![Grafik](/images/x.SVG)](/images/x.SVG)",
    );
  });
});
