// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { syncTree } from "../posting-sync";
import { createReadState, setupReadTracking } from "./read";
import { readMessages } from "./store";

const visit = { first: Date.parse("2026-01-01T00:00:00Z"), start: 0, previous: 0, last: 0 };

describe("guest read tracking", () => {
  beforeEach(() => {
    localStorage.clear();
    document.body.innerHTML = `
      <nav class="cf-thread-list" id="thread-tree">
        <div class="cf-message-header" id="tree-m1"><a class="message-link" href="/m1"><time datetime="2026-12-01T10:00:00Z"></time></a></div>
        <div class="cf-message-header" id="tree-m2"><a class="message-link" href="/m2"><time datetime="2025-12-01T10:00:00Z"></time></a></div>
      </nav>
      <article class="cf-thread-message" id="m1"></article>`;
  });

  it("records the shown message and marks it read in the tree", () => {
    setupReadTracking(createReadState(localStorage, visit));

    expect(readMessages(localStorage).has("1")).toBe(true);
    expect(document.getElementById("tree-m1")?.classList.contains("visited")).toBe(true);
    expect(document.getElementById("tree-m1")?.textContent).toContain("(gelesen)");
  });

  it("marks read messages again after the tree was replaced", () => {
    setupReadTracking(createReadState(localStorage, visit));

    const doc = document.implementation.createHTMLDocument();
    doc.body.innerHTML = `
      <nav class="cf-thread-list" id="thread-tree">
        <div class="cf-message-header" id="tree-m1"><a class="message-link" href="/m1"></a></div>
      </nav>`;
    syncTree(doc);

    expect(document.getElementById("tree-m1")?.classList.contains("visited")).toBe(true);
  });

  it("treats messages older than the first visit as known, not read", () => {
    const state = createReadState(localStorage, visit);
    const old = document.getElementById("tree-m2") as HTMLElement;

    expect(state.isKnown(old)).toBe(true);
    expect(state.isRead(old)).toBe(false);
  });
});
