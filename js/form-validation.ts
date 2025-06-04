type Field = HTMLInputElement | HTMLTextAreaElement;

export const validationText = (field: Field): string => {
  const { validity } = field;

  if (validity.valueMissing) {
    return "darf nicht leer sein";
  }

  if (field.type === "email" && validity.typeMismatch) {
    return "ist keine gültige E-Mail-Adresse";
  }

  if (field.type === "url" && (validity.typeMismatch || validity.patternMismatch)) {
    return "muss mit http:// oder https:// beginnen";
  }

  if (validity.tooShort) {
    return `muss mindestens ${field.minLength} Zeichen lang sein`;
  }

  if (validity.tooLong) {
    return `darf höchstens ${field.maxLength} Zeichen lang sein`;
  }

  return field.validationMessage;
};

const isField = (target: EventTarget | null): target is Field =>
  target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;

const describedBy = (field: Field): string[] =>
  (field.getAttribute("aria-describedby") ?? "").split(" ").filter(Boolean);

export const setupValidation = (form: HTMLFormElement): void => {
  const edited = new WeakSet<Field>();
  let focused = false;

  const labelOf = (field: Field): HTMLLabelElement | null => {
    if (!field.willValidate || !field.id) {
      return null;
    }

    return form.querySelector<HTMLLabelElement>(`label[for="${field.id}"]`);
  };

  const show = (field: Field, label: HTMLLabelElement): void => {
    let error = label.querySelector<HTMLElement>(".cf-field-error");

    if (!error) {
      error = document.createElement("span");
      error.className = "cf-field-error";
      error.id = `${field.id}-errors`;
      error.setAttribute("aria-hidden", "true");
      label.append(error);
    }

    error.textContent = validationText(field);
    field.setAttribute("aria-invalid", "true");
    field.closest(".cf-cgroup")?.classList.add("has-error");

    const described = describedBy(field);

    if (!described.includes(error.id)) {
      field.setAttribute("aria-describedby", [...described, error.id].join(" "));
    }
  };

  const clear = (field: Field, label: HTMLLabelElement): void => {
    const error = label.querySelector<HTMLElement>(".cf-field-error");

    if (error) {
      const rest = describedBy(field).filter((id) => id !== error.id);

      if (rest.length > 0) {
        field.setAttribute("aria-describedby", rest.join(" "));
      } else {
        field.removeAttribute("aria-describedby");
      }

      error.remove();
    }

    field.removeAttribute("aria-invalid");
    field.closest(".cf-cgroup")?.classList.remove("has-error");
  };

  const check = (field: Field, label: HTMLLabelElement): void => {
    if (field.validity.valid) {
      clear(field, label);
    } else {
      show(field, label);
    }
  };

  form.addEventListener(
    "invalid",
    (event) => {
      const field = event.target;

      if (!isField(field)) {
        return;
      }

      const label = labelOf(field);

      if (!label) {
        return;
      }

      event.preventDefault();
      show(field, label);

      if (!focused) {
        focused = true;
        field.focus();
        queueMicrotask(() => {
          focused = false;
        });
      }
    },
    true,
  );

  form.addEventListener("input", (event) => {
    const field = event.target;

    if (!isField(field)) {
      return;
    }

    edited.add(field);

    const label = labelOf(field);

    if (label && field.hasAttribute("aria-invalid") && field.validity.valid) {
      clear(field, label);
    }
  });

  form.addEventListener("focusout", (event) => {
    const field = event.target;

    if (!isField(field) || !edited.has(field)) {
      return;
    }

    const label = labelOf(field);

    if (label) {
      check(field, label);
    }
  });
};
