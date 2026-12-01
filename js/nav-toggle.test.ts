// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from "vitest";

import { setupNavToggle } from "./nav-toggle";

const nav = (): HTMLElement => document.querySelector("nav") as HTMLElement;
const button = (): HTMLButtonElement =>
  document.querySelector(".cf-nav-toggle") as HTMLButtonElement;
const link = (): HTMLAnchorElement => document.querySelector("#more a") as HTMLAnchorElement;
const item = (): HTMLElement => document.querySelector("#forums") as HTMLElement;
const forumButton = (): HTMLButtonElement =>
  document.querySelector("#forums > .cf-nav-dropdown-toggle") as HTMLButtonElement;
const forumLink = (): HTMLAnchorElement =>
  document.querySelector("#forum-menu a") as HTMLAnchorElement;
const outside = (): HTMLAnchorElement => document.querySelector("#outside") as HTMLAnchorElement;

describe("setupNavToggle", () => {
  beforeEach(() => {
    document.body.innerHTML = `
      <nav data-nav-collapsible>
        <div class="links">
          <ul class="primary"><li><a href="/new">neu</a></li></ul>
          <ul id="more"><li><a href="/">Übersicht</a></li></ul>
        </div>
      </nav>`;
    setupNavToggle();
  });

  it("inserts a collapsed toggle button before the list", () => {
    expect(button().textContent).toBe("Menü");
    expect(button().type).toBe("button");
    expect(button().getAttribute("aria-controls")).toBe("more");
    expect(button().getAttribute("aria-expanded")).toBe("false");
    expect(button().nextElementSibling?.id).toBe("more");
    expect(nav().hasAttribute("data-collapsed")).toBe(true);
  });

  it("toggles the list on click", () => {
    button().click();
    expect(button().getAttribute("aria-expanded")).toBe("true");
    expect(nav().hasAttribute("data-collapsed")).toBe(false);

    button().click();
    expect(button().getAttribute("aria-expanded")).toBe("false");
    expect(nav().hasAttribute("data-collapsed")).toBe(true);
  });

  it("collapses on Escape and returns focus to the button", () => {
    button().click();
    link().focus();
    link().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

    expect(button().getAttribute("aria-expanded")).toBe("false");
    expect(nav().hasAttribute("data-collapsed")).toBe(true);
    expect(document.activeElement).toBe(button());
  });
});

describe("dropdown menus", () => {
  beforeEach(() => {
    document.body.innerHTML = `
      <nav data-nav-collapsible>
        <div class="links">
          <ul id="more">
            <li id="forums" data-dropdown-label="Foren">
              <ul id="forum-menu" aria-label="Foren"><li><a href="/all">alle Foren</a></li></ul>
            </li>
            <li><a id="outside" href="/cites">Zitate</a></li>
          </ul>
        </div>
      </nav>`;
    setupNavToggle();
  });

  it("inserts a collapsed button labelled from data-dropdown-label", () => {
    expect(forumButton().textContent).toBe("Foren");
    expect(forumButton().getAttribute("aria-controls")).toBe("forum-menu");
    expect(forumButton().getAttribute("aria-expanded")).toBe("false");
    expect(item().hasAttribute("data-dropdown")).toBe(true);
    expect(item().hasAttribute("data-collapsed")).toBe(true);
  });

  it("closes on Escape, focuses the button and keeps the outer menu open", () => {
    button().click();
    forumButton().click();
    forumLink().focus();
    forumLink().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

    expect(forumButton().getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(forumButton());
    expect(button().getAttribute("aria-expanded")).toBe("true");
  });

  it("leaves Escape to the outer menu when the button is not rendered", () => {
    forumButton().checkVisibility = () => false;
    button().click();
    forumButton().click();
    forumLink().focus();
    forumLink().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));

    expect(button().getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(button());
  });

  it("closes when focus leaves the item", () => {
    forumButton().click();
    forumLink().dispatchEvent(
      new FocusEvent("focusout", { bubbles: true, relatedTarget: outside() }),
    );

    expect(forumButton().getAttribute("aria-expanded")).toBe("false");
  });

  it("stays open when focus moves inside the item", () => {
    forumButton().click();
    forumLink().dispatchEvent(
      new FocusEvent("focusout", { bubbles: true, relatedTarget: forumButton() }),
    );

    expect(forumButton().getAttribute("aria-expanded")).toBe("true");
  });

  it("closes on a click outside", () => {
    forumButton().click();
    outside().dispatchEvent(new MouseEvent("click", { bubbles: true }));

    expect(forumButton().getAttribute("aria-expanded")).toBe("false");
  });
});
