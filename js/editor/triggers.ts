export interface Match {
  kind: "mention" | "emoji" | "smiley" | "typography";
  start: number;
  term: string;
}

const mention = /(?:^|\s)@([^\s@]{1,40})$/u;
const emoji = /(?:^|\s):([\p{L}\p{N}_+-]{2,30})$/u;
const smiley = /(?:^|\s)([:;]\S{0,3}|<3)$/u;

export const typography: readonly (readonly [string, string, string])[] = [
  ["...", "…", "Auslassungspunkte"],
  ["---", "—", "Geviertstrich"],
  ["--", "–", "Halbgeviertstrich (Gedankenstrich)"],
  ["<=>", "⇔", "Doppelpfeil"],
  ["=>", "⇒", "Folgepfeil"],
  ["->", "→", "Pfeil nach rechts"],
  ["<-", "←", "Pfeil nach links"],
  ["=/=", "≠", "Ungleichzeichen"],
  ['""', "„“", "Deutsche Anführungszeichen"],
  ["''", "‚‘", "Halbe Anführungszeichen"],
];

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

export interface TriggerOptions {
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

  if (options.typography) {
    for (const [sequence] of typography) {
      if (before.endsWith(sequence)) {
        return {
          kind: "typography",
          start: before.length - sequence.length,
          term: sequence,
        };
      }
    }
  }

  return null;
};
