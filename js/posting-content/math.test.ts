// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { renderFormulas } from "./math";

describe("renderFormulas", () => {
  it("replaces the TeX source by MathML with the source as annotation", () => {
    const root = document.createElement("div");
    root.className = "cf-posting-content";
    root.innerHTML = '<p>Sei <code class="math-source">$$x^2 &lt; 1$$</code> gegeben.</p>';

    renderFormulas(root);

    expect(root.querySelector("code")).toBeNull();
    expect(root.querySelector("math")?.getAttribute("display")).toBe("block");
    expect(root.querySelector("annotation")?.textContent).toBe("x^2 < 1");
    expect(root.textContent).toMatch(/^Sei .* gegeben\.$/);
  });

  it("puts each formula into a container that can scroll", () => {
    const root = document.createElement("div");
    root.className = "cf-posting-content";
    root.innerHTML =
      '<code class="math-source">$$a$$</code> <code class="math-source">$$b$$</code>';

    renderFormulas(root);

    const formulas = root.querySelectorAll(".formula");
    expect(formulas).toHaveLength(2);
    expect(formulas[0]?.querySelector("math")).not.toBeNull();
    expect(formulas[0]?.getAttribute("tabindex")).toBe("0");
    expect(formulas[0]?.getAttribute("role")).toBe("region");
    expect(formulas[0]?.getAttribute("aria-label")).toBe("Formel");
  });
});
