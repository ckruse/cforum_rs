import { showMessageScore, type Score } from "../message-voting";
import { enhance } from "../posting-content/enhance";
import { syncPostings, syncTree } from "../posting-sync";
import { getDocument, pageUrl } from "../utils";
import { resyncWhenVisible, subscribe, type LiveFrame } from "./connection";
import { markFavicon } from "./favicon";
import { captureFocus, restoreFocus } from "./focus";
import { headerIds, markNew, newIds, restoreMarks } from "./markers";

const MAX_JITTER = 1500;
const TREE_PREFIX = "tree-";

const insertNested = (doc: Document, treeId: string): HTMLElement | undefined => {
  const id = treeId.slice(TREE_PREFIX.length);
  if (document.getElementById(id)) return;

  const item = doc.getElementById(id)?.closest("li");
  const parentId = item?.parentElement
    ?.closest("li")
    ?.querySelector(":scope > article.cf-thread-message")?.id;
  const parentItem = parentId ? document.getElementById(parentId)?.closest("li") : null;
  const freshList = item?.parentElement;
  if (!item || !parentItem || !freshList) return;

  let answers = parentItem.querySelector(":scope > ol.answers");

  if (!answers) {
    answers = document.adoptNode(freshList.cloneNode(false) as Element);
    parentItem.append(answers);
  }

  const node = document.adoptNode(item);
  node.querySelector("article.cf-thread-message")?.classList.add("new");
  answers.append(node);

  return node;
};

export const setupLiveThread = (tree: HTMLElement): void => {
  const topic = tree.dataset.liveTopic;
  if (!topic) return;

  let timer: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;

  const refresh = async (): Promise<void> => {
    timer = undefined;
    const started = ++generation;

    const doc = await getDocument(pageUrl());

    if (!doc || started !== generation) {
      return;
    }

    const current = document.getElementById("thread-tree");
    const before = headerIds(current);
    const focus = current ? captureFocus(current) : null;

    syncTree(doc);
    syncPostings(doc);

    const fresh = document.getElementById("thread-tree");
    const added = newIds(before, fresh);

    if (document.getElementById("postings")) {
      for (const id of added) {
        const node = insertNested(doc, id);
        if (node) void enhance(node);
      }
    }

    restoreFocus(focus);
    restoreMarks();

    const silent = document.querySelector("cf-posting-form[data-thread-id]") !== null;
    if (markNew(added, silent) > 0) markFavicon();
  };

  const whenVisible = resyncWhenVisible(() => void refresh());

  const queue = (): void => {
    timer ??= setTimeout(() => void refresh(), Math.random() * MAX_JITTER);
  };

  subscribe(topic, (frame: LiveFrame) => {
    switch (frame.type) {
      case "message:new":
        markFavicon();
        whenVisible(queue);
        break;

      case "thread:changed":
      case "resync":
        whenVisible(queue);
        break;

      case "message:scored":
        showMessageScore(`m${String(frame.message_id)}`, frame as unknown as Score);
        break;
    }
  });
};
