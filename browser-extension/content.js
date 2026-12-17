/**
 * MyPassKey Browser Extension — Content Script
 * Detects login forms, performs framework-safe autofill, and renders a closed Shadow-DOM
 * save/update login prompt banner without exposing secrets to page JavaScript.
 */

(() => {
  const usePromiseApi = typeof globalThis.browser !== "undefined";
  const api = usePromiseApi ? globalThis.browser : globalThis.chrome;
  const BANNER_HOST_ID = "mypasskey-save-banner-host";
  let lastSubmittedSignature = "";

  function isVisibleInput(el) {
    if (!el || el.disabled || el.readOnly) return false;
    const style = window.getComputedStyle(el);
    if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") {
      return false;
    }
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  }

  function findPasswordInputs(root = document) {
    return Array.from(root.querySelectorAll('input[type="password"]')).filter(isVisibleInput);
  }

  function isLikelyUsernameInput(el) {
    if (!isVisibleInput(el)) return false;
    const type = (el.type || "text").toLowerCase();
    if (!["text", "email", "tel", "url", "search"].includes(type)) return false;
    const ac = (el.getAttribute("autocomplete") || "").toLowerCase();
    if (ac === "username" || ac === "email") return true;
    const hint = `${el.name || ""} ${el.id || ""} ${el.placeholder || ""} ${el.getAttribute("aria-label") || ""}`.toLowerCase();
    return /(user|email|mail|login|account|identifier|phone|handle|uid)/.test(hint);
  }

  function findUsernameInputForPassword(pwInput) {
    const scope = pwInput.form || pwInput.closest("form") || document;
    const inputs = Array.from(scope.querySelectorAll("input")).filter(isVisibleInput);
    const pwIndex = inputs.indexOf(pwInput);

    // 1. Prefer explicit username/email candidates appearing before the password field.
    const candidatesBefore = pwIndex > 0 ? inputs.slice(0, pwIndex).reverse() : [];
    const strongBefore = candidatesBefore.find(isLikelyUsernameInput);
    if (strongBefore) return strongBefore;

    // 2. Fallback to the closest preceding text/email input.
    const anyTextBefore = candidatesBefore.find((el) =>
      ["text", "email", "tel"].includes((el.type || "text").toLowerCase())
    );
    if (anyTextBefore) return anyTextBefore;

    // 3. Fallback anywhere in scope.
    return inputs.find(isLikelyUsernameInput) || null;
  }

  function setNativeInputValue(input, value) {
    const proto = Object.getPrototypeOf(input);
    const descriptor =
      Object.getOwnPropertyDescriptor(proto, "value") ||
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    if (descriptor && typeof descriptor.set === "function") {
      descriptor.set.call(input, value);
    } else {
      input.value = value;
    }
    input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    input.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
  }

  function autofillCredential(username, password) {
    const pwInputs = findPasswordInputs();
    let filledUser = false;
    let filledPass = false;

    if (pwInputs.length > 0) {
      const pw = pwInputs[0];
      const userInput = findUsernameInputForPassword(pw);
      if (userInput && username) {
        setNativeInputValue(userInput, username);
        filledUser = true;
      }
      if (password) {
        setNativeInputValue(pw, password);
        pw.focus();
        filledPass = true;
      }
      return { ok: filledUser || filledPass, filledUser, filledPass };
    }

    // Two-step login flows (e.g. username-only page before password step)
    const allInputs = Array.from(document.querySelectorAll("input")).filter(isVisibleInput);
    const userOnly = allInputs.find(isLikelyUsernameInput);
    if (userOnly && username) {
      setNativeInputValue(userOnly, username);
      userOnly.focus();
      filledUser = true;
      return { ok: true, filledUser, filledPass: false };
    }

    return {
      ok: false,
      filledUser: false,
      filledPass: false,
      error: "No visible login fields found on this page.",
    };
  }

  function sendRuntimeMessage(msg) {
    if (usePromiseApi) {
      return api.runtime.sendMessage(msg).catch(() => null);
    }
    return new Promise((resolve) => {
      try {
        api.runtime.sendMessage(msg, (reply) => {
          if (api.runtime.lastError) {
            resolve(null);
            return;
          }
          resolve(reply);
        });
      } catch (_) {
        resolve(null);
      }
    });
  }

  function captureLoginAttempt(formOrRoot) {
    const root = formOrRoot || document;
    const pwInputs = findPasswordInputs(root);
    const pwInput = pwInputs.find((el) => el.value && el.value.length > 0);
    if (!pwInput) return;

    const password = pwInput.value;
    const userInput = findUsernameInputForPassword(pwInput);
    const username = userInput ? userInput.value.trim() : "";
    const sig = `${window.location.origin}|${username}|${password.length}`;
    if (sig === lastSubmittedSignature) return;
    lastSubmittedSignature = sig;
    setTimeout(() => {
      if (lastSubmittedSignature === sig) lastSubmittedSignature = "";
    }, 3000);

    sendRuntimeMessage({
      type: "login_submitted",
      url: window.location.href,
      title: document.title || window.location.hostname,
      username,
      password,
    }).then((reply) => {
      if (reply && reply.ok && reply.prompt && reply.pending) {
        renderSaveBanner(reply.pending);
      }
    });
  }

  function removeSaveBanner() {
    const existing = document.getElementById(BANNER_HOST_ID);
    if (existing) existing.remove();
  }

  function renderSaveBanner(pending) {
    removeSaveBanner();
    if (!document.body) return;

    const host = document.createElement("div");
    host.id = BANNER_HOST_ID;
    host.style.cssText =
      "position:fixed;top:16px;right:16px;z-index:2147483647;all:initial;position:fixed;top:16px;right:16px;z-index:2147483647;";

    // Closed shadow root prevents host page scripts from reading or altering banner content.
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
      .card {
        width: 328px;
        background: #131822;
        color: #F1F5F9;
        border: 1px solid #2C3649;
        border-radius: 12px;
        box-shadow: 0 18px 40px rgba(0, 0, 0, 0.45);
        font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
        font-size: 13px;
        padding: 14px 16px;
        box-sizing: border-box;
      }
      .hdr {
        display: flex;
        align-items: center;
        justify-content: space-between;
        margin-bottom: 6px;
      }
      .brand {
        font-weight: 700;
        font-size: 13.5px;
        color: #F8FAFC;
      }
      .badge {
        font-size: 11px;
        font-weight: 600;
        color: #A5B4FC;
        background: rgba(99, 102, 241, 0.16);
        padding: 2px 7px;
        border-radius: 999px;
      }
      .desc {
        color: #94A3B8;
        font-size: 12px;
        line-height: 1.45;
        margin: 0 0 10px 0;
      }
      .meta {
        background: #0B0E14;
        border: 1px solid #1E2736;
        border-radius: 8px;
        padding: 8px 10px;
        margin-bottom: 12px;
        font-size: 12px;
      }
      .meta-row {
        display: flex;
        justify-content: space-between;
        gap: 8px;
      }
      .meta-row + .meta-row {
        margin-top: 4px;
      }
      .meta-label { color: #64748B; }
      .meta-val {
        color: #E2E8F0;
        font-weight: 600;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        max-width: 210px;
      }
      .actions {
        display: flex;
        justify-content: flex-end;
        gap: 8px;
      }
      button {
        border-radius: 8px;
        font-size: 12.5px;
        font-weight: 600;
        padding: 7px 12px;
        cursor: pointer;
        border: 1px solid transparent;
      }
      .btn-ghost {
        background: transparent;
        color: #94A3B8;
        border-color: #2C3649;
      }
      .btn-ghost:hover { background: #1E2636; color: #F1F5F9; }
      .btn-primary {
        background: #6366F1;
        color: #FFFFFF;
      }
      .btn-primary:hover { background: #4F46E5; }
      .status {
        margin-top: 8px;
        font-size: 12px;
        color: #34D399;
      }
      .status.err { color: #FB7185; }
    `;

    const isUpdate = pending.status === "password_changed";
    const card = document.createElement("div");
    card.className = "card";

    const hdr = document.createElement("div");
    hdr.className = "hdr";
    const brand = document.createElement("span");
    brand.className = "brand";
    brand.textContent = isUpdate ? "Update password in MyPassKey?" : "Save login to MyPassKey?";
    const badge = document.createElement("span");
    badge.className = "badge";
    badge.textContent = "MyPassKey";
    hdr.append(brand, badge);

    const desc = document.createElement("p");
    desc.className = "desc";
    desc.textContent = isUpdate
      ? "Your previous password will be archived safely in password history."
      : "Encrypted locally with AES-256-GCM inside your MyPassKey vault.";

    const meta = document.createElement("div");
    meta.className = "meta";
    const rowSite = document.createElement("div");
    rowSite.className = "meta-row";
    const lblSite = document.createElement("span");
    lblSite.className = "meta-label";
    lblSite.textContent = "Site";
    const valSite = document.createElement("span");
    valSite.className = "meta-val";
    valSite.textContent = pending.host || pending.url;
    rowSite.append(lblSite, valSite);

    const rowUser = document.createElement("div");
    rowUser.className = "meta-row";
    const lblUser = document.createElement("span");
    lblUser.className = "meta-label";
    lblUser.textContent = "Username";
    const valUser = document.createElement("span");
    valUser.className = "meta-val";
    valUser.textContent = pending.username || "(none)";
    rowUser.append(lblUser, valUser);
    meta.append(rowSite, rowUser);

    const actions = document.createElement("div");
    actions.className = "actions";
    const dismissBtn = document.createElement("button");
    dismissBtn.className = "btn-ghost";
    dismissBtn.type = "button";
    dismissBtn.textContent = "Not now";
    const saveBtn = document.createElement("button");
    saveBtn.className = "btn-primary";
    saveBtn.type = "button";
    saveBtn.textContent = isUpdate ? "Update password" : "Save login";
    actions.append(dismissBtn, saveBtn);

    const statusEl = document.createElement("div");
    statusEl.className = "status";
    statusEl.style.display = "none";

    dismissBtn.addEventListener("click", () => {
      sendRuntimeMessage({ type: "dismiss_pending_save" });
      removeSaveBanner();
    });

    saveBtn.addEventListener("click", async () => {
      saveBtn.disabled = true;
      saveBtn.textContent = "Saving…";
      const resp = await sendRuntimeMessage({ type: "confirm_pending_save" });
      if (resp && resp.ok) {
        statusEl.textContent = isUpdate ? "Password updated in MyPassKey." : "Login saved to MyPassKey.";
        statusEl.className = "status";
        statusEl.style.display = "block";
        setTimeout(removeSaveBanner, 1200);
      } else {
        saveBtn.disabled = false;
        saveBtn.textContent = isUpdate ? "Update password" : "Save login";
        statusEl.textContent = (resp && resp.error) || "Could not save login.";
        statusEl.className = "status err";
        statusEl.style.display = "block";
      }
    });

    card.append(hdr, desc, meta, actions, statusEl);
    shadow.append(style, card);
    document.body.appendChild(host);
  }

  // Listen for standard form submissions.
  document.addEventListener(
    "submit",
    (ev) => {
      if (ev.target instanceof HTMLFormElement) {
        captureLoginAttempt(ev.target);
      }
    },
    true
  );

  // Listen for SPA login submissions triggered via Enter key inside a password input.
  document.addEventListener(
    "keydown",
    (ev) => {
      if (ev.key === "Enter" && ev.target instanceof HTMLInputElement && ev.target.type === "password") {
        captureLoginAttempt(ev.target.form || document);
      }
    },
    true
  );

  function isLikelyLoginSubmitButton(btn) {
    const tag = (btn.tagName || "").toLowerCase();
    const type = (btn.getAttribute("type") || "").toLowerCase();
    if (type === "reset") return false;

    const meta = `${btn.textContent || ""} ${btn.getAttribute("aria-label") || ""} ${btn.getAttribute("title") || ""} ${btn.getAttribute("name") || ""} ${btn.id || ""}`
      .trim()
      .toLowerCase();

    // Ignore password visibility toggles, generators, copy/clear/cancel/back buttons.
    if (/(show|hide|reveal|toggle|eye|visibility|generate|copy|clear|cancel|close|back|forgot|reset)/.test(meta)) {
      return false;
    }

    if (tag === "input" && type === "submit") return true;
    if (tag === "button" && (type === "submit" || (!type && Boolean(btn.closest("form"))))) {
      return true;
    }
    return /(log ?in|sign ?in|sign ?up|register|continue|next|submit|create|save|confirm|enter|unlock)/.test(
      meta
    );
  }

  // Listen for SPA submit button clicks near a filled password input.
  document.addEventListener(
    "click",
    (ev) => {
      const btn =
        ev.target instanceof Element
          ? ev.target.closest('button, input[type="submit"], [role="button"]')
          : null;
      if (!btn || !isLikelyLoginSubmitButton(btn)) return;
      const form = btn.closest("form") || document;
      if (findPasswordInputs(form).some((el) => el.value && el.value.length > 0)) {
        captureLoginAttempt(form);
      }
    },
    true
  );

  // Handle autofill & banner commands from popup / background script.
  api.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg.type !== "string") return false;
    if (msg.type === "autofill") {
      sendResponse(autofillCredential(msg.username || "", msg.password || ""));
      return false;
    }
    if (msg.type === "show_save_banner" && msg.pending) {
      renderSaveBanner(msg.pending);
      sendResponse({ ok: true });
      return false;
    }
    if (msg.type === "read_form_fields") {
      const pws = findPasswordInputs();
      const pw = pws[0] || null;
      const user = pw ? findUsernameInputForPassword(pw) : null;
      sendResponse({
        ok: true,
        username: user ? user.value.trim() : "",
        hasPassword: Boolean(pw && pw.value),
        password: pw ? pw.value : "",
      });
      return false;
    }
    return false;
  });

  // Check if a pending save prompt survived a post-login redirect.
  sendRuntimeMessage({ type: "get_pending_save" }).then((reply) => {
    if (reply && reply.ok && reply.pending) {
      renderSaveBanner(reply.pending);
    }
  });
})();
