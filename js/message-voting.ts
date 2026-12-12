import { announce } from "./announce";
import { messageVotingSelector } from "./selectors";
import { postForm } from "./utils";
import { setPressed } from "./vote-button";

export interface Score {
  score: string;
  score_title: string;
  score_details: string;
}

interface VotingResult extends Score {
  vote: "up" | "down" | null;
  accepted: boolean;
  accept_url: string;
  user_score: string;
  message: string;
}

export const showScore = (votes: Element | null | undefined, result: Score): void => {
  const score = votes?.querySelector('[aria-hidden="true"]');
  const title = votes?.querySelector(".visually-hidden");

  if (score) score.textContent = result.score;
  if (title) title.textContent = result.score_title;

  const target = votes?.getAttribute("popovertarget");
  const popover = target ? document.getElementById(target) : null;

  if (popover) popover.textContent = result.score_details;
  else if (votes instanceof HTMLElement) votes.title = result.score_details;
};

const showAcceptance = (article: HTMLElement, tree: Element | null, result: VotingResult): void => {
  const button = article.querySelector<HTMLButtonElement>(`${messageVotingSelector} button.accept`);

  if (button?.form) {
    setPressed(button, result.accepted);
    button.form.action = result.accept_url;
  }

  article.classList.toggle("accepted-answer", result.accepted);
  tree?.classList.toggle("accepted-answer", result.accepted);
};

export const showMessageScore = (id: string, result: Score): void => {
  const article = document.getElementById(id);

  showScore(article?.querySelector(`${messageVotingSelector} .votes`), result);
  showScore(document.getElementById(`tree-${id}`)?.querySelector(".votes"), result);
  showScore(article?.querySelector(".cf-voting-area.top .votes"), result);
};

const showResult = (article: HTMLElement, result: VotingResult): void => {
  const tree = document.getElementById(`tree-${article.id}`);

  showMessageScore(article.id, result);

  setPressed(article.querySelector(".vote-up"), result.vote === "up");
  setPressed(article.querySelector(".vote-down"), result.vote === "down");

  showAcceptance(article, tree, result);

  const userScore = document.getElementById("user-score");
  if (userScore) userScore.textContent = result.user_score;
};

const submit = async (
  article: HTMLElement,
  form: HTMLFormElement,
  button: HTMLButtonElement,
): Promise<void> => {
  button.setAttribute("aria-disabled", "true");
  const result = await postForm<VotingResult>(form);
  button.removeAttribute("aria-disabled");

  if (!result.ok) {
    form.submit();
    return;
  }

  showResult(article, result.value);

  if (button.classList.contains("accept")) {
    announce(result.value.message);
  } else {
    announce(`${result.value.message} ${result.value.score_title}`);
  }
};

export const setupMessageVoting = (): void => {
  document.addEventListener("submit", (event) => {
    const form = event.target instanceof HTMLFormElement ? event.target : null;
    const button = event.submitter instanceof HTMLButtonElement ? event.submitter : null;
    const article = form
      ?.closest(messageVotingSelector)
      ?.closest<HTMLElement>("article.cf-thread-message");
    if (!form || !button || !article) return;

    event.preventDefault();
    if (button.getAttribute("aria-disabled") === "true") return;

    void submit(article, form, button);
  });
};
