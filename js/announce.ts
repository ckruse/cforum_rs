export const createLiveRegion = (): HTMLElement => {
  const region = document.createElement("p");
  region.className = "visually-hidden cf-live-region";
  region.setAttribute("aria-live", "polite");

  return region;
};

const liveRegion = (): HTMLElement => {
  const existing =
    document.querySelector<HTMLElement>("dialog[open] .cf-live-region") ??
    document.getElementById("live-region");

  if (existing) {
    return existing;
  }

  const region = createLiveRegion();
  region.id = "live-region";
  document.body.append(region);

  return region;
};

export const announce = (message: string): void => {
  const target = liveRegion();
  target.textContent = "";

  setTimeout(() => {
    target.textContent = message;
  }, 50);
};
