// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { observeScrollables, updateScrollable } from "./scrollables";

const region = (scrollWidth: number, clientWidth: number): HTMLElement => {
  const element = document.createElement("div");
  element.className = "table-scroll";
  element.setAttribute("tabindex", "0");
  element.setAttribute("role", "region");
  element.setAttribute("aria-label", "Tabelle");
  Object.defineProperty(element, "scrollWidth", { configurable: true, value: scrollWidth });
  Object.defineProperty(element, "clientWidth", { configurable: true, value: clientWidth });
  return element;
};

const resize = (element: HTMLElement, scrollWidth: number): void => {
  Object.defineProperty(element, "scrollWidth", { configurable: true, value: scrollWidth });
};

describe("updateScrollable", () => {
  it("keeps tab stop and region for scrolling areas", () => {
    const element = region(500, 300);

    updateScrollable(element);

    expect(element.getAttribute("tabindex")).toBe("0");
    expect(element.getAttribute("role")).toBe("region");
    expect(element.getAttribute("aria-label")).toBe("Tabelle");
  });

  it("removes them where nothing scrolls and restores them when it does", () => {
    const element = region(300, 300);

    updateScrollable(element);

    expect(element.hasAttribute("tabindex")).toBe(false);
    expect(element.hasAttribute("role")).toBe(false);
    expect(element.hasAttribute("aria-label")).toBe(false);

    resize(element, 500);
    updateScrollable(element);

    expect(element.getAttribute("tabindex")).toBe("0");
    expect(element.getAttribute("role")).toBe("region");
    expect(element.getAttribute("aria-label")).toBe("Tabelle");
  });

  it("leaves attributes alone the element never had", () => {
    const element = document.createElement("pre");
    element.setAttribute("tabindex", "0");
    Object.defineProperty(element, "scrollWidth", { value: 500 });
    Object.defineProperty(element, "clientWidth", { value: 300 });

    updateScrollable(element);

    expect(element.hasAttribute("role")).toBe(false);
  });
});

describe("observeScrollables", () => {
  it("updates scrollables when the container resizes", () => {
    let notify: (() => void) | undefined;
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          notify = callback;
        }

        observe(): void {}
      },
    );

    const container = document.createElement("div");
    container.className = "cf-posting-content";
    const element = region(300, 300);
    container.append(element);
    document.body.append(container);

    updateScrollable(element);
    observeScrollables(container);
    resize(element, 500);
    notify?.();

    expect(element.getAttribute("tabindex")).toBe("0");
    vi.unstubAllGlobals();
  });
});
