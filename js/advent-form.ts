import { adventAuthorSelector } from "./selectors";

export const toggleAuthorFields = (user: HTMLInputElement, author: HTMLInputElement): void => {
  const userGroup = user.closest<HTMLElement>(".cf-cgroup");
  const authorGroup = author.closest<HTMLElement>(".cf-cgroup");

  if (!userGroup || !authorGroup) {
    return;
  }

  const userChosen = user.value.trim() !== "";

  authorGroup.hidden = userChosen;
  userGroup.hidden = !userChosen && author.value.trim() !== "";
};

export const setupAdventAuthorToggle = (root: ParentNode = document): void => {
  for (const form of root.querySelectorAll<HTMLFormElement>(adventAuthorSelector)) {
    const user = form.querySelector<HTMLInputElement>("#advent_day_user");
    const author = form.querySelector<HTMLInputElement>("#advent_day_author");

    if (!user || !author) {
      continue;
    }

    user.addEventListener("change", () => toggleAuthorFields(user, author));
    author.addEventListener("change", () => toggleAuthorFields(user, author));
    toggleAuthorFields(user, author);
  }
};
