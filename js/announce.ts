const liveRegion = (): HTMLElement => {
  const existing = document.getElementById("live-region");

  if (existing) {
    return existing;
  }

  const region = document.createElement("p");
  region.id = "live-region";
  region.className = "visually-hidden";
  region.setAttribute("aria-live", "polite");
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
