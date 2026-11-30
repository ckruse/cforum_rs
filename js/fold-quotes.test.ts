// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { setupFoldQuotes } from "./fold-quotes";

const posting = (quote: string): string => `
  <article class="cf-thread-message" id="m1">
    <div class="cf-posting-content"><blockquote><p>${quote}</p></blockquote><p>Antwort</p></div>
  </article>`;

const quote = (): HTMLElement => document.querySelector("blockquote") as HTMLElement;
const unfoldButton = (): HTMLButtonElement | null => document.querySelector(".cf-quote-unfold");

describe("setupFoldQuotes", () => {
  it("unfolds a long quote once and moves the focus to it", () => {
    document.body.innerHTML = posting("x".repeat(400));
    setupFoldQuotes();

    expect(quote().classList.contains("cf-quote-folded")).toBe(true);

    unfoldButton()?.click();

    expect(quote().classList.contains("cf-quote-folded")).toBe(false);
    expect(unfoldButton()).toBeNull();
    expect(document.activeElement).toBe(quote());
  });

  it("leaves a short quote alone", () => {
    document.body.innerHTML = posting("kurz");
    setupFoldQuotes();

    expect(quote().classList.contains("cf-quote-folded")).toBe(false);
    expect(unfoldButton()).toBeNull();
  });
});
