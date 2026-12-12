// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { setupCiteForm, setupCiteVoting } from "./cites";

const ROOT = "https://forum.example.org/";

const input = (url: HTMLInputElement, value: string): void => {
  url.value = value;
  url.dispatchEvent(new Event("input"));
};

describe("cite form", () => {
  it("hides the author for messages of this forum", () => {
    document.body.innerHTML = `
      <form data-cite-form="${ROOT}">
        <div class="cf-cgroup"><input name="url"></div>
        <div class="cf-cgroup" id="author"><input name="author"></div>
      </form>`;

    setupCiteForm();

    const url = document.querySelector<HTMLInputElement>('input[name="url"]')!;
    const author = document.getElementById("author")!;

    expect(author.hidden).toBe(false);

    input(url, `${ROOT}self/2024/jan/5/ein-thema/1234#m1234`);
    expect(author.hidden).toBe(true);

    input(url, "https://other.example.org/self/2024/jan/5/ein-thema/1234");
    expect(author.hidden).toBe(false);
  });
});

const setup = () => {
  document.body.innerHTML = `
    <article class="cf-cite" data-cite-id="1">
      <div class="cf-voting-area">
        <form method="post" action="/cites/1/vote">
          <input type="hidden" name="return_to" value="/cites/voting">
          <button type="submit" name="type" value="down" class="vote-down" aria-pressed="true" title="negativ bewertet" data-title="negativ bewerten" data-pressed-title="negativ bewertet"></button>
        </form>
        <button type="button" class="votes" popovertarget="cite-1-score-details"><span aria-hidden="true">–</span><span class="visually-hidden">Bewertung: noch keine Stimmen</span></button>
        <span id="cite-1-score-details" class="score-details" popover aria-hidden="true">noch keine Stimmen</span>
        <form method="post" action="/cites/1/vote">
          <input type="hidden" name="return_to" value="/cites/voting">
          <button type="submit" name="type" value="up" class="vote-up" aria-pressed="false" title="positiv bewerten" data-title="positiv bewerten" data-pressed-title="positiv bewertet"></button>
        </form>
      </div>
    </article>`;

  const button = document.querySelector<HTMLButtonElement>(".vote-up")!;
  return { button, form: button.form! };
};

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("cite voting", () => {
  beforeAll(() => setupCiteVoting());

  afterEach(() => vi.restoreAllMocks());

  it("updates score and pressed state", async () => {
    const { button, form } = setup();
    const result = {
      score: "+1",
      score_title: "Bewertung: +1 (1 positiv, 0 negativ)",
      score_details: "1 positiv, 0 negativ",
      vote: "up",
      message: "gespeichert",
    };
    const fetch = vi.spyOn(globalThis, "fetch").mockResolvedValue(Response.json(result));

    button.click();
    await settle();

    expect(fetch).toHaveBeenCalledWith(form.action, expect.anything());

    const body = fetch.mock.calls[0]![1]!.body as URLSearchParams;
    expect(body.get("type")).toBe("up");
    expect(body.get("return_to")).toBe("/cites/voting");
    expect(form.ownerDocument.querySelector(".votes")!.textContent).toBe(
      "+1Bewertung: +1 (1 positiv, 0 negativ)",
    );
    expect(document.getElementById("cite-1-score-details")!.textContent).toBe(
      "1 positiv, 0 negativ",
    );
    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(button.title).toBe("positiv bewertet");

    const down = document.querySelector<HTMLButtonElement>(".vote-down")!;
    expect(down.getAttribute("aria-pressed")).toBe("false");
    expect(down.title).toBe("negativ bewerten");
  });

  it("falls back to a plain submit on errors", async () => {
    const { button, form } = setup();
    vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response("", { status: 500 }));
    const submit = vi.spyOn(form, "submit").mockImplementation(() => {});

    button.click();
    await settle();

    expect(submit).toHaveBeenCalled();
    expect(form.querySelector<HTMLInputElement>('input[type="hidden"][name="type"]')?.value).toBe(
      "up",
    );
  });
});
