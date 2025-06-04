export interface Match {
  kind: "mention" | "emoji" | "smiley" | "typography";
  start: number;
  term: string;
}

const mention = /(?:^|\s)@([^\s@]{1,40})$/u;
const emoji = /(?:^|\s):([\p{L}\p{N}_+-]{2,30})$/u;
const smiley = /(?:^|\s)(:-?\)|;-?\)|:-?D|:-?P|:-?\(|:-?O|:-?\||:'-?\(|:'-?\)|<3)$/u;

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

export const findTrigger = (before: string, withTypography: boolean): Match | null => {
  let found = mention.exec(before);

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

  if (found?.[1]) {
    return {
      kind: "smiley",
      start: before.length - found[1].length,
      term: found[1],
    };
  }

  if (withTypography) {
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
