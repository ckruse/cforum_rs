// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupNestedFold } from "./nested-fold";

const posting = (id: string, classes: string): string => `
  <article class="cf-thread-message ${classes}" id="${id}">
    <header class="posting-header"><a class="permalink" href="#${id}"></a></header>
    <div class="cf-posting-content"></div>
  </article>`;

const element = (id: string): HTMLElement => document.getElementById(id) as HTMLElement;
const button = (id: string): HTMLButtonElement =>
  element(id).querySelector(".cf-message-header-unfold-button") as HTMLButtonElement;
const all = (): HTMLButtonElement => document.querySelector(".cf-fold-all") as HTMLButtonElement;

describe("setupNestedFold", () => {
  beforeEach(() => {
    location.hash = "";
    Element.prototype.scrollIntoView = () => {};
    document.body.innerHTML = `<div class="cf-thread-nested" data-fold>
      ${posting("m1", "active")}${posting("m2", "folded")}${posting("m3", "")}
    </div>`;
    setupNestedFold();
  });

  it("names the state of every posting", () => {
    expect(button("m1").textContent).toBe("zuklappen");
    expect(button("m1").getAttribute("aria-expanded")).toBe("true");
    expect(button("m2").textContent).toBe("aufklappen");
    expect(button("m2").getAttribute("aria-expanded")).toBe("false");
    expect(button("m2").getAttribute("aria-describedby")).toBe("m2-title");
  });

  it("toggles one posting", () => {
    button("m2").click();
    expect(element("m2").classList.contains("folded")).toBe(false);
    button("m3").click();
    expect(element("m3").classList.contains("folded")).toBe(true);
  });

  it("toggles all postings", () => {
    expect(all().textContent).toBe("alle aufklappen");
    all().click();
    expect(document.querySelector(".folded")).toBeNull();
    expect(all().textContent).toBe("alle zuklappen");
    all().click();
    expect(document.querySelectorAll("article.folded").length).toBe(3);
  });

  it("unfolds the target of a jump and folds the previous one", () => {
    location.hash = "#m2";
    window.dispatchEvent(new Event("hashchange"));
    expect(element("m2").classList.contains("folded")).toBe(false);
    expect(element("m2").classList.contains("active")).toBe(true);
    expect(element("m1").classList.contains("active")).toBe(false);
    expect(element("m1").classList.contains("folded")).toBe(true);
  });

  it("survives a malformed hash", async () => {
    location.hash = "#%";
    document.body.innerHTML = `<div class="cf-thread-nested" data-fold>${posting("m9", "")}</div>`;
    expect(() => setupNestedFold()).not.toThrow();

    document
      .querySelector(".cf-thread-nested")
      ?.insertAdjacentHTML("beforeend", posting("m10", ""));
    await Promise.resolve();
    expect(button("m10")).not.toBeNull();
  });

  it("does nothing without the option", () => {
    document.body.innerHTML = `<div class="cf-thread-nested">${posting("m9", "")}</div>`;
    setupNestedFold();
    expect(document.querySelector(".cf-message-header-unfold-button")).toBeNull();
  });
});
