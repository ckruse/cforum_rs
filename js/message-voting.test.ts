// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupMessageVoting, showMessageScore } from "./message-voting";

const ACTION = "https://forum.example.org/self/2025/nov/24/thema/2";

const button = (
  action: string,
  cls: string,
  pressed: boolean,
  label = "",
  pressedTitle = "",
): string => `
  <form method="post" action="${ACTION}/${action}" class="cf-inline-form">
    <input type="hidden" name="return_to" value="/self">
    <input type="hidden" name="withdraw" value="${pressed ? "yes" : "no"}">
    <button type="submit" class="vote-button ${cls}" aria-pressed="${pressed}" title="${pressed ? pressedTitle : label}" data-title="${label}" data-pressed-title="${pressedTitle}">
      <span class="visually-hidden">${label}</span>
    </button>
  </form>`;

const setup = () => {
  document.body.innerHTML = `
    <div id="alerts-container"></div>
    <span id="user-score">10</span>
    <div class="cf-message-header" id="tree-m2"><span class="votes"><span aria-hidden="true">–</span><span class="visually-hidden">Bewertung: –</span></span></div>
    <article class="cf-thread-message" id="m2">
      <div class="cf-voting-area top" aria-hidden="true"><button type="button" class="votes" popovertarget="m2-score-details" tabindex="-1"><span aria-hidden="true">–</span></button></div>
      <div class="cf-voting-area bottom">
        ${button("accept", "accept", false, "Als Lösung akzeptieren", "Als Lösung akzeptiert")}
        ${button("downvote", "vote-down", false, "negativ bewerten", "negativ bewertet")}
        <button type="button" class="votes" popovertarget="m2-score-details"><span aria-hidden="true">–</span><span class="visually-hidden">Bewertung: –</span></button>
        <span id="m2-score-details" class="score-details" popover aria-hidden="true">noch keine Stimmen</span>
        ${button("upvote", "vote-up", true, "positiv bewerten", "positiv bewertet")}
      </div>
    </article>`;
};

const result = {
  score: "−1",
  score_title: "Bewertung: −1 (0 positiv, 1 negativ)",
  score_details: "0 positiv, 1 negativ",
  vote: "down",
  accepted: false,
  accept_url: `${ACTION}/accept`,
  user_score: "9",
  message: "Die Bewertung wurde gespeichert.",
};

const withdraw = (submitter: HTMLButtonElement): string | undefined =>
  submitter.form?.querySelector<HTMLInputElement>('[name="withdraw"]')?.value;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const announced = async (): Promise<string | null | undefined> => {
  await new Promise((resolve) => setTimeout(resolve, 60));
  return document.querySelector('[aria-live="polite"]')?.textContent;
};

const click = async (selector: string): Promise<HTMLButtonElement> => {
  const element = document.querySelector<HTMLButtonElement>(selector)!;
  element.click();
  await settle();
  return element;
};

describe("message voting", () => {
  beforeAll(() => setupMessageVoting());

  afterEach(() => vi.restoreAllMocks());

  it("updates scores, pressed state and the own score", async () => {
    setup();
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(result));

    const down = await click(".vote-down");

    expect(fetch).toHaveBeenCalledWith(
      `${ACTION}/downvote`,
      expect.objectContaining({
        method: "POST",
        headers: { accept: "application/json" },
      }),
    );
    const votes = document.querySelector<HTMLElement>(".cf-voting-area.bottom .votes")!;
    expect(votes.textContent).toBe("−1Bewertung: −1 (0 positiv, 1 negativ)");
    expect(votes.hasAttribute("title")).toBe(false);
    expect(document.getElementById("m2-score-details")!.textContent).toBe("0 positiv, 1 negativ");
    const top = document.querySelector<HTMLElement>(".cf-voting-area.top .votes")!;
    expect(top.textContent).toBe("−1");
    expect(document.querySelector<HTMLElement>("#tree-m2 .votes")!.title).toBe(
      "0 positiv, 1 negativ",
    );
    expect(document.querySelector("#tree-m2 .votes")!.textContent).toBe(
      "−1Bewertung: −1 (0 positiv, 1 negativ)",
    );
    expect(down.getAttribute("aria-pressed")).toBe("true");
    expect(down.title).toBe("negativ bewertet");
    expect(down.textContent!.trim()).toBe("negativ bewerten");

    const up = document.querySelector<HTMLButtonElement>(".vote-up")!;
    expect(up.getAttribute("aria-pressed")).toBe("false");
    expect(up.title).toBe("positiv bewerten");
    expect(withdraw(down)).toBe("yes");
    expect(withdraw(up)).toBe("no");
    expect(document.getElementById("user-score")!.textContent).toBe("9");
    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(down.hasAttribute("aria-disabled")).toBe(false);
    expect(await announced()).toBe(
      "Die Bewertung wurde gespeichert. Bewertung: −1 (0 positiv, 1 negativ)",
    );
  });

  it("switches the accept button", async () => {
    setup();
    vi.spyOn(globalThis, "fetch").mockResolvedValue(
      Response.json({
        ...result,
        accepted: true,
        accept_url: `${ACTION}/unaccept`,
        message: "Die Antwort wurde als Lösung akzeptiert.",
      }),
    );

    const accept = await click("button.accept");

    expect(accept.getAttribute("aria-pressed")).toBe("true");
    expect(accept.title).toBe("Als Lösung akzeptiert");
    expect(accept.textContent!.trim()).toBe("Als Lösung akzeptieren");
    expect(accept.form!.action).toBe(`${ACTION}/unaccept`);
    expect(document.getElementById("m2")!.classList.contains("accepted-answer")).toBe(true);
    expect(document.getElementById("tree-m2")!.classList.contains("accepted-answer")).toBe(true);

    expect(document.querySelector("#alerts-container .cf-alert")).toBeNull();
    expect(await announced()).toBe("Die Antwort wurde als Lösung akzeptiert.");
  });

  it("ignores clicks while a request is pending", async () => {
    setup();
    const fetch = vi.spyOn(globalThis, "fetch").mockReturnValue(new Promise(() => {}));
    const form = document.querySelector<HTMLButtonElement>(".vote-up")!.form!;
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});

    await click(".vote-up");
    await click(".vote-up");

    expect(fetch).toHaveBeenCalledTimes(1);
    expect(submit).not.toHaveBeenCalled();
  });

  it("falls back to a plain submit on errors", async () => {
    setup();
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 403 }));
    const form = document.querySelector<HTMLButtonElement>(".vote-up")!.form!;
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});

    await click(".vote-up");

    expect(submit).toHaveBeenCalled();
  });

  it("keeps the screen reader text in a top area without voting controls", () => {
    document.body.innerHTML = `
      <article class="cf-thread-message" id="m3">
        <div class="cf-voting-area top"><span class="votes"><span aria-hidden="true">–</span><span class="visually-hidden">Bewertung: –</span></span></div>
      </article>`;

    showMessageScore("m3", result);

    const votes = document.querySelector(".cf-voting-area.top .votes");
    expect(votes?.querySelector('[aria-hidden="true"]')?.textContent).toBe("−1");
    expect(votes?.querySelector(".visually-hidden")?.textContent).toBe(
      "Bewertung: −1 (0 positiv, 1 negativ)",
    );
  });
});
