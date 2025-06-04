export interface Edit {
  value: string;
  start: number;
  end: number;
}

const lineStart = (value: string, pos: number): number => value.lastIndexOf("\n", pos - 1) + 1;

const lineEnd = (value: string, pos: number): number => {
  const end = value.indexOf("\n", pos);
  return end === -1 ? value.length : end;
};

export const toggleInline = (edit: Edit, marker: string, placeholder: string): Edit => {
  const { value, start, end } = edit;
  const m = marker.length;
  const selected = value.slice(start, end);

  if (value.slice(start - m, start) === marker && value.slice(end, end + m) === marker) {
    return {
      value: value.slice(0, start - m) + selected + value.slice(end + m),
      start: start - m,
      end: end - m,
    };
  }

  if (selected.length >= 2 * m && selected.startsWith(marker) && selected.endsWith(marker)) {
    const inner = selected.slice(m, -m);

    return {
      value: value.slice(0, start) + inner + value.slice(end),
      start,
      end: start + inner.length,
    };
  }

  const text = selected || placeholder;

  return {
    value: value.slice(0, start) + marker + text + marker + value.slice(end),
    start: start + m,
    end: start + m + text.length,
  };
};

const selectedLines = ({ value, start, end }: Edit) => {
  const from = lineStart(value, start);
  const to = lineEnd(value, end > start && value[end - 1] === "\n" ? end - 1 : end);
  return { from, to, lines: value.slice(from, to).split("\n") };
};

const separation = (value: string, from: number): string =>
  from === 0 || value.slice(0, from).endsWith("\n\n") ? "" : "\n";

const toggleLines = (edit: Edit, prefix: (i: number) => string, pattern: RegExp): Edit => {
  const { value } = edit;
  const { from, to, lines } = selectedLines(edit);
  const content = lines.filter((line) => line.trim() !== "");
  const remove = content.length > 0 && content.every((line) => pattern.test(line));

  if (remove) {
    const replaced = lines.map((line) => line.replace(pattern, "")).join("\n");

    return {
      value: value.slice(0, from) + replaced + value.slice(to),
      start: from,
      end: from + replaced.length,
    };
  }

  let n = 0;
  const replaced = lines
    .map((line) => (line.trim() === "" && lines.length > 1 ? line : prefix(n++) + line))
    .join("\n");
  const before = separation(value, from);

  return {
    value: value.slice(0, from) + before + replaced + value.slice(to),
    start: from + before.length,
    end: from + before.length + replaced.length,
  };
};

export const toggleHeading = (edit: Edit): Edit => toggleLines(edit, () => "# ", /^#{1,6} /);
export const toggleQuote = (edit: Edit): Edit => toggleLines(edit, () => "> ", /^> ?/);
export const toggleList = (edit: Edit): Edit => toggleLines(edit, () => "- ", /^[-*+] /);
export const toggleNumberedList = (edit: Edit): Edit =>
  toggleLines(edit, (i) => `${i + 1}. `, /^\d+\. /);

export const toggleCodeBlock = (edit: Edit, language = ""): Edit => {
  const { value } = edit;
  const { from, to, lines } = selectedLines(edit);
  const inner = lines.join("\n");

  const open = /^~~~[^\n]*$/;
  const before = value.slice(0, from).split("\n");
  const after = value.slice(to).split("\n");
  const fenceBefore = before.length >= 2 ? before[before.length - 2] : undefined;
  const fenceAfter = after.length >= 2 ? after[1] : undefined;

  if (fenceBefore !== undefined && open.test(fenceBefore) && fenceAfter === "~~~") {
    const start = from - fenceBefore.length - 1;
    const end = to + 1 + fenceAfter.length;

    return {
      value: value.slice(0, start) + inner + value.slice(end),
      start,
      end: start + inner.length,
    };
  }

  const separator = separation(value, from);
  const fenced = `${separator}~~~${language}\n${inner}\n~~~`;
  const contentStart = from + separator.length + 4 + language.length;

  return {
    value: value.slice(0, from) + fenced + value.slice(to),
    start: contentStart,
    end: contentStart + inner.length,
  };
};

export const toggleCode = (edit: Edit): Edit =>
  edit.value.slice(edit.start, edit.end).includes("\n")
    ? toggleCodeBlock(edit)
    : toggleInline(edit, "`", "Code");

const escapeLinkText = (text: string): string => text.replace(/[[\]]/g, (c) => `\\${c}`);

const escapeLinkTarget = (url: string): string =>
  url.replace(/[()\s]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0")}`);

export const insertLink = (edit: Edit, text: string, url: string): Edit => {
  const link = text.trim()
    ? `[${escapeLinkText(text.trim())}](${escapeLinkTarget(url.trim())})`
    : `<${url.trim()}>`;

  return insertText(edit, link, true);
};

export const insertImage = (
  edit: Edit,
  location: string,
  description: string,
  title: string,
): Edit => {
  const target = escapeLinkTarget(location);
  const size = /\.svg$/i.test(location) ? "" : "?size=medium";
  const quoted = title.trim() ? ` "${title.trim().replace(/["\\]/g, (c) => `\\${c}`)}"` : "";
  const image = `[![${escapeLinkText(description.trim())}](${target}${size}${quoted})](${target})`;

  return insertText(edit, image, true);
};

export const insertText = (edit: Edit, text: string, select = false): Edit => ({
  value: edit.value.slice(0, edit.start) + text + edit.value.slice(edit.end),
  start: select ? edit.start : edit.start + text.length,
  end: edit.start + text.length,
});

export const writingPosition = (value: string): number => {
  const quote = value.search(/^>/m);
  const gap = value.indexOf("\n\n");

  if (gap !== -1 && (quote === -1 || gap < quote)) {
    return gap + 1;
  }

  return quote === -1 ? 0 : quote;
};

export const continueBlock = (edit: Edit): Edit | null => {
  const { value, start, end } = edit;

  if (start !== end) {
    return null;
  }

  const from = lineStart(value, start);
  const to = lineEnd(value, start);
  const item = /^(\s*)(?:[-*+]|(\d+)\.) /.exec(value.slice(from, to));

  if (!item || start < from + item[0].length) {
    return null;
  }

  if (value.slice(from + item[0].length, to).trim() === "") {
    return {
      value: value.slice(0, from) + value.slice(to),
      start: from,
      end: from,
    };
  }

  const next = item[2] === undefined ? item[0] : `${item[1]}${Number(item[2]) + 1}. `;

  return insertText(edit, `\n${next}`);
};

const quoteLines = (text: string): string =>
  text
    .trim()
    .split(/\r\n|\r|\n/)
    .map((line) => `> ${line}`)
    .join("\n");

export const replaceQuote = (content: string, selection: string): string => {
  const quoted = quoteLines(selection);
  const lines = content.split("\n");
  const first = lines.findIndex((line) => line.startsWith(">"));

  if (first !== -1) {
    let last = first;

    while (lines[last + 1]?.startsWith(">")) {
      last++;
    }

    lines.splice(first, last - first + 1, ...quoted.split("\n"));
    return lines.join("\n");
  }

  const position = writingPosition(content);

  return `${content.slice(0, position)}${quoted}\n${content.slice(position)}`;
};

export const linkFromPaste = (edit: Edit, pasted: string): Edit | null => {
  const selected = edit.value.slice(edit.start, edit.end);
  const url = pasted.trim();

  if (
    !selected.trim() ||
    selected.includes("\n") ||
    !/^https?:\/\/\S+$/.test(url) ||
    /^https?:\/\//.test(selected)
  ) {
    return null;
  }

  return insertLink(edit, selected, url);
};
