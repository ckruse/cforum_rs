// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupNestedFold } from "./nested-fold";
import { syncPostings } from "./posting-sync";

const posting = (id: string, classes: string, footer = "old"): string => `
  <article class="cf-thread-message ${classes}" id="${id}">
    <header class="posting-header"><a class="permalink" href="#${id}"></a></header>
    <div class="cf-posting-content"></div>
    <footer class="posting-footer">${footer}</footer>
  </article>`;

const moderated = (deleted: boolean, text: string): string => `
  <article class="cf-thread-message" id="m1">
    <header class="posting-header"><div class="details">${deleted ? '<span class="cf-posting-state">gelöscht</span>' : ""}</div></header>
    ${text ? `<p class="cf-moderation-text">${text}</p>` : ""}
    <div class="cf-posting-content${deleted ? " deleted" : ""}"><p>Inhalt</p></div>
    <footer class="posting-footer"></footer>
  </article>`;

const freshDocument = (html: string): Document =>
  new DOMParser().parseFromString(`<body>${html}</body>`, "text/html");

const classes = (id: string): DOMTokenList =>
  (document.getElementById(id) as HTMLElement).classList;

describe("syncPostings", () => {
  beforeEach(() => {
    document.body.innerHTML = "";
  });

  it("keeps a locally unfolded posting open", () => {
    document.body.innerHTML = posting("m1", "");
    syncPostings(freshDocument(posting("m1", "folded")));
    expect(classes("m1").contains("folded")).toBe(false);
  });

  it("keeps a locally folded posting folded", () => {
    document.body.innerHTML = posting("m1", "folded");
    syncPostings(freshDocument(posting("m1", "")));
    expect(classes("m1").contains("folded")).toBe(true);
  });

  it("keeps a locally moved active posting", () => {
    document.body.innerHTML = posting("m1", "folded") + posting("m2", "active");
    syncPostings(freshDocument(posting("m1", "active") + posting("m2", "folded")));

    expect(classes("m1").contains("active")).toBe(false);
    expect(classes("m1").contains("folded")).toBe(true);
    expect(classes("m2").contains("active")).toBe(true);
    expect(classes("m2").contains("folded")).toBe(false);
  });

  it("keeps the new marker", () => {
    document.body.innerHTML = posting("m1", "new");
    syncPostings(freshDocument(posting("m1", "")));
    expect(classes("m1").contains("new")).toBe(true);
  });

  it("takes over server classes", () => {
    document.body.innerHTML = posting("m1", "subscribed");
    syncPostings(freshDocument(posting("m1", "visited accepted-answer")));

    expect(classes("m1").contains("visited")).toBe(true);
    expect(classes("m1").contains("accepted-answer")).toBe(true);
    expect(classes("m1").contains("subscribed")).toBe(false);
  });

  it("replaces the footer", () => {
    document.body.innerHTML = posting("m1", "");
    syncPostings(freshDocument(posting("m1", "", "fresh")));
    expect(document.querySelector("#m1 .posting-footer")?.textContent).toBe("fresh");
  });

  it("keeps the fold button consistent in the nested view", () => {
    location.hash = "";
    Element.prototype.scrollIntoView = () => {};
    document.body.innerHTML = `<div class="cf-thread-nested" data-fold>${posting("m1", "active")}${posting("m2", "folded")}</div>`;
    setupNestedFold();

    const button = document.querySelector(
      "#m2 .cf-message-header-unfold-button",
    ) as HTMLButtonElement;
    button.click();

    syncPostings(freshDocument(posting("m1", "active") + posting("m2", "folded")));

    expect(classes("m2").contains("folded")).toBe(false);
    expect(button.textContent).toBe("zuklappen");
    expect(button.getAttribute("aria-expanded")).toBe("true");
  });

  it("takes over the moderation state", () => {
    document.body.innerHTML = moderated(false, "");
    const content = document.querySelector("#m1 .cf-posting-content");
    syncPostings(freshDocument(moderated(true, "Spam")));

    expect(document.querySelector("#m1 .cf-posting-state")?.textContent).toBe("gelöscht");
    expect(document.querySelector("#m1 .posting-header + .cf-moderation-text")?.textContent).toBe(
      "Spam",
    );
    expect(document.querySelector("#m1 .cf-posting-content")).toBe(content);
    expect(content?.classList.contains("deleted")).toBe(true);

    syncPostings(freshDocument(moderated(false, "")));

    expect(document.querySelector("#m1 .cf-posting-state")).toBeNull();
    expect(document.querySelector("#m1 .cf-moderation-text")).toBeNull();
    expect(content?.classList.contains("deleted")).toBe(false);
  });
});
