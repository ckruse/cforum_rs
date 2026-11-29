export const tagsCloudSelector = "[data-tags-cloud]";
export const userSelectorInputSelector = 'input[data-user-selector="single"]';
export const groupAddRowSelector = "button[data-group-add-row]";
export const groupRemoveRowSelector = "button[data-group-remove-row]";
export const groupRowsSelector = "[data-group-rows]";
export const groupMemberSearchSelector = "input[data-group-member-search]";
export const inlineAnswerSelector = "a[data-inline-answer]";
export const editorSelector = `cf-editor, cf-posting-form, cf-tag-input, ${inlineAnswerSelector}`;
export const validatedFormSelector = "form[data-validate]";
export const confirmButtonSelector = "button[data-confirm]";
export const citeFormSelector = "form[data-cite-form]";
export const citeVotingSelector = ".cf-cite .cf-voting-area";
export const messageVotingSelector = ".cf-thread-message .cf-voting-area.bottom";
export const threadActionsSelector = ".cf-message-header :is(.thread-icons, .message-icons) form";
export const markUnreadSelector = ".cf-thread-message .controls form";
export const postingActionsSelector = ".cf-thread-message .posting-footer form";
export const moderationDialogSelector =
  ':is(.message-icons, .admin-links) a:is([href*="/delete"], [href*="/no-answer"])';
export const flagFormSelector = "form[data-flag-form]";
export const passwordInputSelector = 'input[type="password"]';
export const activityChartSelector = ".cf-activity-chart";
export const highlightSelector = ".cf-posting-content code[class*='language-']";
export const mathSelector = ".cf-posting-content code.math-source";
export const nestedFoldSelector = ".cf-thread-nested[data-fold]";
export const nestedMarkReadSelector = ".cf-thread-nested[data-mark-read]";
export const liveSelector = "body[data-user-id], [data-live-topic]";
export const scrollableSelector =
  ".cf-posting-content :is(pre.code-block, .table-scroll, .formula)";
export const adventCalendarSelector = "[data-advent-calendar]";
