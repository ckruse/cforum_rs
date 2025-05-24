let region: HTMLElement | undefined;

const liveRegion = (): HTMLElement => {
  if (!region?.isConnected) {
    region = document.createElement("p");
    region.className = "visually-hidden";
    region.setAttribute("aria-live", "polite");
    document.body.append(region);
  }

  return region;
};

export const announce = (message: string): void => {
  const target = liveRegion();
  target.textContent = "";

  setTimeout(() => {
    target.textContent = message;
  }, 50);
};
