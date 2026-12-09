// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { renderFormulas } from "./math";

vi.hoisted(() => {
  Object.defineProperty(document, "compatMode", { value: "CSS1Compat", configurable: true });

  const styles = new WeakMap<Element, CSSStyleDeclaration>();

  Object.defineProperty(Element.prototype, "style", {
    configurable: true,
    get(this: Element) {
      const style = styles.get(this) ?? document.createElement("span").style;
      styles.set(this, style);
      return style;
    },
  });
});

describe("renderFormulas", () => {
  it("renders a formula within a sentence inline", () => {
    const root = document.createElement("div");
    root.className = "cf-posting-content";
    root.innerHTML = '<p>Sei <code class="math-source">$$x^2 &lt; 1$$</code> gegeben.</p>';

    renderFormulas(root);

    expect(root.querySelector("code")).toBeNull();
    expect(root.querySelector("math")?.getAttribute("display")).not.toBe("block");
    expect(root.querySelector(".formula")?.hasAttribute("tabindex")).toBe(false);
    expect(root.textContent).toMatch(/^Sei .* gegeben\.$/);
  });

  it("renders a display formula as a scrollable block with the source as annotation", () => {
    const root = document.createElement("div");
    root.className = "cf-posting-content";
    root.innerHTML = '<p><code class="math-source math-display">$$x^2 &lt; 1$$</code></p>';

    renderFormulas(root);

    const formula = root.querySelector(".formula-display");
    expect(formula?.querySelector("math")?.getAttribute("display")).toBe("block");
    expect(formula?.querySelector("annotation")?.textContent).toBe("x^2 < 1");
    expect(formula?.getAttribute("tabindex")).toBe("0");
    expect(formula?.getAttribute("role")).toBe("region");
    expect(formula?.getAttribute("aria-label")).toBe("Formel");
  });
});
