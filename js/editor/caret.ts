const copied = [
  "boxSizing",
  "width",
  "borderTopWidth",
  "borderRightWidth",
  "borderBottomWidth",
  "borderLeftWidth",
  "paddingTop",
  "paddingRight",
  "paddingBottom",
  "paddingLeft",
  "fontFamily",
  "fontSize",
  "fontWeight",
  "fontStyle",
  "letterSpacing",
  "lineHeight",
  "tabSize",
  "textIndent",
  "textTransform",
  "wordSpacing",
] as const;

export const caretOffset = (
  textarea: HTMLTextAreaElement,
  position: number,
): { top: number; left: number } => {
  const style = getComputedStyle(textarea);
  const mirror = document.createElement("div");

  for (const property of copied) {
    mirror.style[property] = style[property];
  }

  mirror.style.position = "absolute";
  mirror.style.visibility = "hidden";
  mirror.style.whiteSpace = "pre-wrap";
  mirror.style.overflowWrap = "break-word";
  mirror.style.top = "0";
  mirror.style.left = "-9999px";
  mirror.textContent = textarea.value.slice(0, position);

  const marker = document.createElement("span");
  marker.textContent = textarea.value.slice(position) || ".";
  mirror.append(marker);
  document.body.append(mirror);

  const lineHeight = Number.parseFloat(style.lineHeight) || Number.parseFloat(style.fontSize) * 1.2;
  const offset = {
    top: marker.offsetTop - textarea.scrollTop + lineHeight,
    left: marker.offsetLeft - textarea.scrollLeft,
  };

  mirror.remove();
  return offset;
};
