// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { markSubmitted, settleDrafts } from "../drafts";
import { collectFields, DRAFT_PREFIX, readDraft, writeDraft } from "./drafts";

const KEY = "/self/2024/oct/30/x/1/new";

const form = (): HTMLFormElement => {
  document.body.innerHTML = `
    <cf-posting-form data-draft-key="${KEY}">
      <form>
        <input name="subject" value="Betreff">
        <textarea name="content">Text</textarea>
        <input name="tags" value="css"><input name="tags" value=""><input name="tags" value="html">
        <input type="checkbox" name="save_identity" value="true">
        <button name="preview" value="yes">Vorschau</button>
      </form>
    </cf-posting-form>`;

  return document.querySelector("form")!;
};

const navigation = (redirectCount: number): void => {
  vi.spyOn(performance, "getEntriesByType").mockReturnValue([
    { type: "navigate", redirectCount } as PerformanceNavigationTiming,
  ]);
};

describe("drafts", () => {
  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("collects the fields, tags as a list", () => {
    expect(collectFields(form())).toEqual({
      subject: "Betreff",
      content: "Text",
      tags: ["css", "html"],
      save_identity: false,
    });
  });

  it("expires old drafts", () => {
    writeDraft(localStorage, "k", { content: "x" }, 0);

    expect(readDraft(localStorage, "k", 1000)?.fields).toEqual({
      content: "x",
    });
    expect(readDraft(localStorage, "k", 31 * 24 * 60 * 60 * 1000)).toBeNull();
  });

  it("ignores drafts without fields", () => {
    localStorage.setItem(DRAFT_PREFIX + "k", JSON.stringify({ savedAt: 0, fields: "x" }));

    expect(readDraft(localStorage, "k", 1000)).toBeNull();
  });

  it("removes the draft only once the posting was saved", () => {
    writeDraft(localStorage, KEY, { content: "x" });

    navigation(0);
    markSubmitted(KEY);
    settleDrafts();

    expect(readDraft(localStorage, KEY)).not.toBeNull();

    navigation(1);
    markSubmitted(KEY);
    settleDrafts();

    expect(readDraft(localStorage, KEY)).toBeNull();
  });
});
