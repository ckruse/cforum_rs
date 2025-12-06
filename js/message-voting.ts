import { showSuccess } from "./alerts";
import { announce } from "./announce";
import { messageVotingSelector } from "./selectors";
import { postForm } from "./utils";

interface VotingResult {
  score: string;
  score_title: string;
  vote: "up" | "down" | null;
  accepted: boolean;
  accept_url: string;
  user_score: string;
  message: string;
}

const showScore = (votes: Element | null | undefined, result: VotingResult): void => {
  const score = votes?.querySelector('[aria-hidden="true"]');
  const title = votes?.querySelector(".visually-hidden");

  if (score) score.textContent = result.score;
  if (title) title.textContent = result.score_title;
};

const showAcceptance = (article: HTMLElement, tree: Element | null, result: VotingResult): void => {
  const button = article.querySelector<HTMLButtonElement>(`${messageVotingSelector} button.accept`);

  if (button?.form) {
    button.setAttribute("aria-pressed", String(result.accepted));
    button.form.action = result.accept_url;
  }

  article.classList.toggle("accepted-answer", result.accepted);
  tree?.classList.toggle("accepted-answer", result.accepted);
};

const showResult = (article: HTMLElement, result: VotingResult): void => {
  const tree = document.getElementById(`tree-${article.id}`);

  showScore(article.querySelector(`${messageVotingSelector} .votes`), result);
  showScore(tree?.querySelector(".votes"), result);

  const top = article.querySelector(".cf-voting-area.top .votes");
  if (top) top.textContent = result.score;

  article.querySelector(".vote-up")?.setAttribute("aria-pressed", String(result.vote === "up"));
  article.querySelector(".vote-down")?.setAttribute("aria-pressed", String(result.vote === "down"));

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
    showSuccess(result.value.message);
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
