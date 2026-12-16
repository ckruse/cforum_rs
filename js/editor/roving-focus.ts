export const rovingTarget = (key: string, current: number, count: number): number => {
  switch (key) {
    case "ArrowRight":
      return (current + 1) % count;
    case "ArrowLeft":
      return (current - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return -1;
  }
};

export const moveRovingFocus = (items: HTMLElement[], next: number): void => {
  for (const [index, item] of items.entries()) {
    item.tabIndex = index === next ? 0 : -1;
  }

  items[next]?.focus();
};
