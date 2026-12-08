import { setupAlerts } from "./alerts";
import { settleDrafts } from "./drafts";
import { report, setupErrorReporting } from "./error-reporting";
import { setupPostingDisclosures } from "./posting-disclosures";
import {
  activityChartSelector,
  adventAuthorSelector,
  adventCalendarSelector,
  citeFormSelector,
  citeVotingSelector,
  confirmButtonSelector,
  editorSelector,
  eventGeocoderSelector,
  eventMapSelector,
  flagFormSelector,
  foldQuotesSelector,
  groupMemberSearchSelector,
  groupRowsSelector,
  messageVotingSelector,
  moderationDialogSelector,
  highlightSelector,
  liveSelector,
  guestSelector,
  logoutFormSelector,
  manifestSelector,
  markUnreadSelector,
  mathSelector,
  nestedFoldSelector,
  nestedMarkReadSelector,
  nestedSelector,
  passwordInputSelector,
  postingActionsSelector,
  pushSettingsSelector,
  scrollableSelector,
  shareFormSelector,
  tagsCloudSelector,
  threadActionsSelector,
  userSelectorInputSelector,
  validatedFormSelector,
  webShareSelector,
} from "./selectors";

void setupErrorReporting();
document.documentElement.classList.add("js");
setupPostingDisclosures();
settleDrafts();
setupAlerts();

const manifest = document.querySelector<HTMLLinkElement>(manifestSelector);

if ("serviceWorker" in navigator && manifest?.dataset.sw) {
  const serviceWorkerUrl = manifest.dataset.sw;

  void import("./pwa").then(({ registerServiceWorker }) => registerServiceWorker(serviceWorkerUrl));

  const pushSettings = document.querySelector<HTMLElement>(pushSettingsSelector);
  const logoutForm = document.querySelector<HTMLFormElement>(logoutFormSelector);

  if (pushSettings || logoutForm) {
    void import("./push").then(({ setupPushSettings, setupLogoutEndpoint, reactivateDevice }) => {
      if (pushSettings) setupPushSettings(pushSettings);
      if (!logoutForm) return;

      setupLogoutEndpoint(logoutForm);
      void reactivateDevice(logoutForm).catch(() => undefined);
    });
  }
}

if (document.querySelector(adventCalendarSelector)) {
  void import("./advent").then(({ setupAdventCalendar }) => setupAdventCalendar());
}

if (document.querySelector(adventAuthorSelector)) {
  void import("./advent-form").then(({ setupAdventAuthorToggle }) => setupAdventAuthorToggle());
}

if (document.querySelector(tagsCloudSelector)) {
  void import("./tags-cloud").then(({ enhanceTagsCloud }) => enhanceTagsCloud());
}

if (document.querySelector(userSelectorInputSelector)) {
  void import("./user-selector").then(({ setupUserSelectors }) => setupUserSelectors());
}

if (document.querySelector(groupRowsSelector)) {
  void import("./group-rows").then(({ setupGroupRows }) => setupGroupRows());
}

if (document.querySelector(groupMemberSearchSelector)) {
  void import("./group-members").then(({ setupGroupMembers }) => setupGroupMembers());
}

if (document.querySelector(editorSelector)) {
  void import("./editor/index");
}

if (document.querySelector(validatedFormSelector)) {
  void import("./form-validation").then(({ setupValidation }) => {
    for (const form of document.querySelectorAll<HTMLFormElement>(validatedFormSelector)) {
      setupValidation(form);
    }
  });
}

if (document.querySelector(eventMapSelector)) {
  void import("./event-map").then(({ setupEventMaps }) => setupEventMaps());
}

if (document.querySelector(eventGeocoderSelector)) {
  void import("./event-geocoder").then(({ setupEventGeocoders }) => setupEventGeocoders());
}

if (document.querySelector(confirmButtonSelector)) {
  void import("./confirm-button").then(({ setupConfirmButtons }) => setupConfirmButtons());
}

if (document.querySelector(`${citeFormSelector}, ${citeVotingSelector}`)) {
  void import("./cites").then(({ setupCiteForm, setupCiteVoting }) => {
    setupCiteForm();
    setupCiteVoting();
  });
}

if (document.querySelector(messageVotingSelector)) {
  void import("./message-voting").then(({ setupMessageVoting }) => setupMessageVoting());
}

if (document.querySelector(threadActionsSelector)) {
  void import("./thread-actions").then(({ setupThreadActions }) => setupThreadActions());
}

if (document.querySelector(guestSelector)) {
  void import("./guest/index").then(({ setupGuest }) => setupGuest());
}

if (document.querySelector(markUnreadSelector)) {
  void import("./mark-unread").then(({ setupMarkUnread }) => setupMarkUnread());
}

if (document.querySelector(postingActionsSelector)) {
  void import("./posting-actions").then(({ setupPostingActions }) => setupPostingActions());
}

if (document.querySelector(moderationDialogSelector)) {
  void import("./moderation-dialog").then(({ setupModerationDialog }) => setupModerationDialog());
}

if (document.querySelector(flagFormSelector)) {
  void import("./flag").then(({ setupFlagForm }) => setupFlagForm());
}

if (document.querySelector(webShareSelector) || document.querySelector(shareFormSelector)) {
  void import("./share").then(({ setupShare }) => setupShare());
}

if (document.querySelector(passwordInputSelector)) {
  void import("./show-password").then(({ setupShowPassword }) => setupShowPassword());
}

if (document.querySelector(nestedSelector)) {
  void import("./nested-navigation").then(({ setupNestedNavigation }) => setupNestedNavigation());
}

if (document.querySelector(nestedFoldSelector)) {
  void import("./nested-fold").then(({ setupNestedFold }) => setupNestedFold());
}

if (document.querySelector(foldQuotesSelector)) {
  void import("./fold-quotes").then(({ setupFoldQuotes }) => setupFoldQuotes());
}

if (document.querySelector(nestedMarkReadSelector)) {
  void import("./nested-mark-read").then(({ setupNestedMarkRead }) => setupNestedMarkRead());
}

if (typeof WebSocket !== "undefined" && document.querySelector(liveSelector)) {
  void import("./live/index").then(({ setupLive }) => setupLive());
}

if (document.querySelector(activityChartSelector)) {
  void import("./activity-chart")
    .then(({ setupActivityChart }) => setupActivityChart())
    .catch((error: unknown) => {
      console.error("activity chart:", error);
      report(error);
    });
}

const enhancements: Promise<void>[] = [];

if (document.querySelector(highlightSelector)) {
  enhancements.push(import("./posting-content/highlight").then(({ highlight }) => highlight()));
}

if (document.querySelector(mathSelector)) {
  enhancements.push(
    import("./posting-content/math").then(({ renderFormulas }) => renderFormulas()),
  );
}

if (enhancements.length > 0 || document.querySelector(scrollableSelector)) {
  void Promise.allSettled(enhancements)
    .then(() => import("./posting-content/scrollables"))
    .then(({ watchScrollables }) => watchScrollables());
}
