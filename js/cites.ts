import { announce } from "./announce";
import { citeFormSelector } from "./selectors";
import { postJson } from "./utils";

const MESSAGE_PATH = /^[\w-]+\/\d{4,}\/[a-z]{3}\/\d{1,2}\/[^/]+\/\d+$/;

type CiteVote = "up" | "down";

interface VoteResult {
  score: string;
  score_title: string;
  vote: CiteVote | null;
  message: string;
}

export const isMessageUrl = (value: string, root: string): boolean => {
  if (!value.startsWith(root)) return false;
  const path = value.slice(root.length).split(/[#?]/, 1)[0] ?? "";
  return MESSAGE_PATH.test(path);
};

export const setupCiteForm = (): void => {
  const form = document.querySelector<HTMLFormElement>(citeFormSelector);
  const url = form?.querySelector<HTMLInputElement>('input[name="url"]');
  const author = form?.querySelector('input[name="author"]')?.closest<HTMLElement>(".cf-cgroup");
  const root = form?.dataset.citeForm;
  if (!url || !author || !root) return;

  const update = (): void => {
    author.hidden = isMessageUrl(url.value.trim(), root);
  };

  url.addEventListener("input", update);
  update();
};

const showResult = (cite: Element, result: VoteResult): void => {
  const votes = cite.querySelector(".votes");
  const score = votes?.querySelector('[aria-hidden="true"]');
  const title = votes?.querySelector(".visually-hidden");

  if (score) score.textContent = result.score;
  if (title) title.textContent = result.score_title;

  cite.querySelector(".vote-up")?.setAttribute("aria-pressed", String(result.vote === "up"));
  cite.querySelector(".vote-down")?.setAttribute("aria-pressed", String(result.vote === "down"));

  announce(result.message);
};

const submitClassic = (form: HTMLFormElement, button: HTMLButtonElement): void => {
  const choice = document.createElement("input");
  choice.type = "hidden";
  choice.name = button.name;
  choice.value = button.value;
  form.append(choice);
  form.submit();
};

const vote = async (
  cite: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  button.disabled = true;

  const result = await postJson<VoteResult>(`/api/cites/${cite.dataset.citeId}/vote`, {
    type: button.value,
  });

  button.disabled = false;

  if (result.ok) {
    showResult(cite, result.value);
  } else {
    submitClassic(form, button);
  }
};

export const setupCiteVoting = (): void => {
  document.addEventListener("submit", (event) => {
    const form = event.target instanceof HTMLFormElement ? event.target : null;
    const button = event.submitter instanceof HTMLButtonElement ? event.submitter : null;
    const cite = form?.closest(".cf-voting-area")?.closest<HTMLElement>(".cf-cite[data-cite-id]");
    if (!form || !cite || !button) return;

    event.preventDefault();
    void vote(cite, form, button);
  });
};
