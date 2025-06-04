import { CfEditor } from "./editor-element";
import { setupInlineForms } from "./inline-forms";
import { CfPostingForm } from "./posting-form-element";
import { CfTagInput } from "./tag-input-element";

customElements.define("cf-editor", CfEditor);
customElements.define("cf-tag-input", CfTagInput);
customElements.define("cf-posting-form", CfPostingForm);
setupInlineForms();
