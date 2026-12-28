interface TypographyEntry {
  sequence: string;
  replacement: string;
  name: string;
  pair?: boolean;
  after?: RegExp;
}

export type Match =
  | { kind: "mention" | "emoji" | "smiley"; start: number; term: string }
  | { kind: "typography"; start: number; term: string; replacements: TypographyEntry[] };

const mention = /(?:^|\s)@([^\s@]{1,40})$/u;
const emoji = /(?:^|\s):([\p{L}\p{N}_+-]{2,30})$/u;
const smiley = /(?:^|\s)([:;]\S{0,3}|<3)$/u;

export const typography: readonly TypographyEntry[] = [
  { sequence: '"', replacement: "„“", name: "Deutsche Anführungszeichen", pair: true },
  { sequence: '"', replacement: "»«", name: "Guillemets", pair: true },
  { sequence: '"', replacement: "“”", name: "Englische Anführungszeichen", pair: true },
  { sequence: "'", replacement: "‚‘", name: "Halbe Anführungszeichen", pair: true },
  { sequence: "'", replacement: "›‹", name: "Halbe Guillemets", pair: true },
  { sequence: "'", replacement: "‘’", name: "Halbe englische Anführungszeichen", pair: true },
  { sequence: "'", replacement: "’", name: "Apostroph", after: /\p{L}$/u },
  { sequence: "-", replacement: "–", name: "Halbgeviertstrich (Gedankenstrich)" },
  { sequence: "-", replacement: "−", name: "Minuszeichen" },
  { sequence: "--", replacement: "–", name: "Halbgeviertstrich (Gedankenstrich)" },
  { sequence: "---", replacement: "—", name: "Geviertstrich" },
  { sequence: "...", replacement: "…", name: "Auslassungspunkte" },
  { sequence: "->", replacement: "→", name: "Pfeil nach rechts" },
  { sequence: "<-", replacement: "←", name: "Pfeil nach links" },
  { sequence: "=>", replacement: "⇒", name: "Folgepfeil" },
  { sequence: "<=>", replacement: "⇔", name: "Doppelpfeil" },
  { sequence: "<=", replacement: "≤", name: "Kleiner oder gleich" },
  { sequence: ">=", replacement: "≥", name: "Größer oder gleich" },
  { sequence: "!=", replacement: "≠", name: "Ungleichzeichen" },
  { sequence: "=/=", replacement: "≠", name: "Ungleichzeichen" },
  { sequence: "+-", replacement: "±", name: "Plusminus" },
  { sequence: "x", replacement: "×", name: "Malzeichen", after: /\d$/u },
  { sequence: "(c)", replacement: "©", name: "Copyright" },
  { sequence: "(r)", replacement: "®", name: "Eingetragene Marke" },
  { sequence: "(tm)", replacement: "™", name: "Marke" },
];

const longestSequence = Math.max(...typography.map((entry) => entry.sequence.length));

const starters: Readonly<Record<string, RegExp>> = {
  '"': /(?:^|[\s(])$/u,
  "'": /(?:^|[\s(])$/u,
  "-": /\S[^\S\n]+$/u,
  "<": /(?:^|\s)$/u,
  "=": /(?:^|\s)$/u,
};

const fence = /^ {0,3}(?:```|~~~)/u;

export const smileys: Readonly<Record<string, string>> = {
  ":)": "🙂",
  ":-)": "🙂",
  ";)": "😉",
  ";-)": "😉",
  ":D": "😀",
  ":-D": "😀",
  ":P": "😛",
  ":-P": "😛",
  ":(": "🙁",
  ":-(": "🙁",
  ":O": "😮",
  ":-O": "😮",
  ":|": "😐",
  ":-|": "😐",
  ":'(": "😢",
  ":'-(": "😢",
  ":')": "😂",
  ":'-)": "😂",
  "<3": "❤️",
};

interface TriggerOptions {
  mentions: boolean;
  typography: boolean;
}

export const matchingSmileys = (term: string): [string, string][] => {
  const found = new Map<string, string>();

  for (const [key, symbol] of Object.entries(smileys)) {
    if (key.startsWith(term) && !found.has(symbol)) {
      found.set(symbol, key);
    }
  }

  return [...found].map(([symbol, key]) => [key, symbol]);
};

const insideCodeOrMath = (before: string): boolean => {
  const prose: string[] = [];
  let inFence = false;

  for (const line of before.split("\n")) {
    if (fence.test(line)) {
      inFence = !inFence;
    } else if (!inFence) {
      prose.push(line);
    }
  }

  if (inFence) {
    return true;
  }

  const text = prose.join("\n").replace(/`[^`\n]*`/gu, "");
  const lastLine = text.slice(text.lastIndexOf("\n") + 1);

  if (lastLine.includes("`")) {
    return true;
  }

  return (text.match(/\$\$/gu)?.length ?? 0) % 2 === 1;
};

const allowed = (entry: TypographyEntry, token: string, rest: string): boolean => {
  if (entry.after) {
    return entry.after.test(rest);
  }

  if (token.length === 1) {
    return starters[token]?.test(rest) ?? false;
  }

  return true;
};

export const matchingTypography = (
  before: string,
): { term: string; replacements: TypographyEntry[] } | null => {
  for (let length = Math.min(longestSequence, before.length); length > 0; length--) {
    const token = before.slice(-length);
    const rest = before.slice(0, -length);
    const candidates = typography.filter(
      (entry) => entry.sequence.startsWith(token) && allowed(entry, token, rest),
    );

    if (candidates.length === 0) {
      continue;
    }

    const exact = candidates.filter((entry) => entry.sequence === token);
    const longer = candidates.filter((entry) => entry.sequence !== token);
    const unique = new Map<string, TypographyEntry>();

    for (const entry of [...exact, ...longer]) {
      if (!unique.has(entry.replacement)) {
        unique.set(entry.replacement, entry);
      }
    }

    return { term: token, replacements: [...unique.values()] };
  }

  return null;
};

export const findTrigger = (before: string, options: TriggerOptions): Match | null => {
  let found = options.mentions ? mention.exec(before) : null;

  if (found?.[1]) {
    return {
      kind: "mention",
      start: before.length - found[1].length - 1,
      term: found[1],
    };
  }

  found = emoji.exec(before);

  if (found?.[1]) {
    return {
      kind: "emoji",
      start: before.length - found[1].length - 1,
      term: found[1],
    };
  }

  found = smiley.exec(before);
  const term = found?.[1];

  if (term && Object.keys(smileys).some((key) => key.startsWith(term))) {
    return {
      kind: "smiley",
      start: before.length - term.length,
      term,
    };
  }

  if (!options.typography || insideCodeOrMath(before)) {
    return null;
  }

  const typographic = matchingTypography(before);

  if (typographic) {
    return {
      kind: "typography",
      start: before.length - typographic.term.length,
      ...typographic,
    };
  }

  return null;
};
