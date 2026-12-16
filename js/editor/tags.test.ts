import { describe, expect, it } from "vitest";

import { matchingTags, resolveTag, suggestFromText, type TagChoice } from "./tags";

const tags: TagChoice[] = [
  {
    tag_id: 1,
    tag_name: "javascript",
    num_messages: 10,
    suggest: true,
    synonyms: ["js", "ecmascript"],
  },
  { tag_id: 2, tag_name: "java", num_messages: 3, suggest: true, synonyms: [] },
  { tag_id: 3, tag_name: "css", num_messages: 20, suggest: true, synonyms: ["stylesheets"] },
  { tag_id: 4, tag_name: "design", num_messages: 30, suggest: true, synonyms: [] },
  { tag_id: 5, tag_name: "c++", num_messages: 5, suggest: true, synonyms: [] },
  { tag_id: 6, tag_name: "jquery", num_messages: 50, suggest: false, synonyms: [] },
];

describe("tags", () => {
  it("resolves synonyms to their tag", () => {
    expect(resolveTag(tags, " JS ")?.tag_name).toBe("javascript");
    expect(resolveTag(tags, "html")).toBeUndefined();
  });

  it("matches names and synonyms by prefix, most used first, without chosen ones", () => {
    expect(matchingTags(tags, "ja", []).map(({ tag }) => tag.tag_name)).toEqual([
      "javascript",
      "java",
    ]);
    expect(matchingTags(tags, "sty", [])).toEqual([{ tag: tags[2], via: "stylesheets" }]);
    expect(matchingTags(tags, "ja", ["javascript"]).map(({ tag }) => tag.tag_name)).toEqual([
      "java",
    ]);
  });

  it("does not suggest tags marked as not to be suggested", () => {
    expect(matchingTags(tags, "jq", [])).toEqual([]);
    expect(suggestFromText(tags, "Mein jQuery geht nicht", [])).toEqual([]);
  });

  it("suggests tags from the text, ignoring quotes and code", () => {
    const text = "Mein CSS geht nicht.\n> javascript im Zitat\n~~~\njava im Code\n~~~";

    expect(suggestFromText(tags, text, []).map((tag) => tag.tag_name)).toEqual(["css"]);
  });

  it("suggests only whole-word mentions of names and synonyms", () => {
    const text = "Die Farbe des Buttons per ECMAScript in C++ ändern";

    expect(suggestFromText(tags, text, []).map((tag) => tag.tag_name)).toEqual([
      "javascript",
      "c++",
    ]);
  });
});
