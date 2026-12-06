// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupNestedFold } from "./nested-fold";
import { setupNestedNavigation } from "./nested-navigation";

const treeEntry = (id: string, active: boolean): string => `
  <div class="cf-message-header${active ? " active" : ""}" id="tree-m${id}">
    <a class="message-link" href="/t/${id}#m${id}"${active ? ' aria-current="true"' : ""}>${id}</a>
  </div>`;

const posting = (id: string, subject: string, active: boolean): string => `
  <article class="cf-thread-message${active ? " active" : ""}" id="m${id}">
    <header class="posting-header">
      <h2 class="subject" id="m${id}-title"><a href="/t/${id}#m${id}">${subject}</a></h2>
      <div class="details">
        <span class="author">Autor ${id}</span>
        <a class="permalink" href="/t/${id}#m${id}"${active ? ' aria-current="true"' : ""}><time>Datum ${id}</time></a>
      </div>
    </header>
  </article>`;

const element = (id: string): HTMLElement => document.getElementById(id) as HTMLElement;
const treeLink = (id: string): HTMLAnchorElement =>
  element(`tree-m${id}`).querySelector("a") as HTMLAnchorElement;

const click = (target: HTMLElement, init: MouseEventInit = {}): boolean =>
  target.dispatchEvent(
    new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...init }),
  );

describe("setupNestedNavigation", () => {
  beforeEach(() => {
    history.replaceState(null, "", "/t/1#m1");
    document.title = "Frage von Autor 1, Datum 1 – Forum";
    Element.prototype.scrollIntoView = () => {};

    document.body.innerHTML = `
      <nav class="subnav"><ul><li><a id="toggle" href="/t/1?rm=thread#m1">Thread-Ansicht</a></li></ul></nav>
      <nav class="cf-skip-links"><ul><li><a href="#postings">Zu den Beiträgen</a></li></ul></nav>
      <nav id="thread-tree">${treeEntry("1", true)}${treeEntry("2", false)}</nav>
      <div class="cf-thread-nested" id="postings" data-fold>
        ${posting("1", "Frage", true)}
        <ol><li>${posting("2", "Antwort", false)}</li></ol>
      </div>`;

    setupNestedNavigation();
  });

  it("activates a posting from the tree without loading the page", () => {
    expect(click(treeLink("2"))).toBe(false);

    expect(location.pathname).toBe("/t/2");
    expect(element("m2").classList.contains("active")).toBe(true);
    expect(treeLink("2").getAttribute("aria-current")).toBe("true");
    expect(document.activeElement).toBe(element("m2-title"));
    expect(document.title).toBe("Antwort von Autor 2, Datum 2 – Forum");
    expect((element("toggle") as HTMLAnchorElement).href).toBe(
      new URL("/t/2?rm=thread#m2", location.href).href,
    );
    expect(document.querySelector('.cf-skip-links a[href="#m2"]')).not.toBeNull();
  });

  it("leaves modified clicks to the browser", () => {
    expect(click(treeLink("2"), { ctrlKey: true })).toBe(true);
  });

  it("restores the active posting on history navigation", () => {
    click(treeLink("2"));
    history.replaceState({ messageId: "1" }, "", "/t/1#m1");
    window.dispatchEvent(new PopStateEvent("popstate", { state: history.state }));

    expect(element("m1").classList.contains("active")).toBe(true);
    expect(document.activeElement).toBe(element("m1-title"));
  });

  it("folds the previous posting when folding is enabled", () => {
    setupNestedFold();
    click(treeLink("2"));

    expect(element("m1").classList.contains("folded")).toBe(true);
  });
});
