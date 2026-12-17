/**
 * MyPassKey Browser Extension — Popup Controller
 */

const usePromiseApi = typeof globalThis.browser !== "undefined";
const api = usePromiseApi ? globalThis.browser : globalThis.chrome;

const statusPill = document.getElementById("status-pill");
const errorBox = document.getElementById("error-box");
const matchesSection = document.getElementById("matches-section");
const hostLabel = document.getElementById("host-label");
const matchCount = document.getElementById("match-count");
const matchesList = document.getElementById("matches-list");
const emptyMatches = document.getElementById("empty-matches");
const toolsSection = document.getElementById("tools-section");
const pendingCard = document.getElementById("pending-save-card");
const pendingTitle = document.getElementById("pending-title");
const pendingMeta = document.getElementById("pending-meta");
const btnPendingSave = document.getElementById("btn-pending-save");
const btnPendingDismiss = document.getElementById("btn-pending-dismiss");
const btnGen = document.getElementById("btn-gen");
const genBox = document.getElementById("gen-box");
const genValue = document.getElementById("gen-value");
const btnGenCopy = document.getElementById("btn-gen-copy");
const btnGenRegen = document.getElementById("btn-gen-regen");
const btnToggleAdd = document.getElementById("btn-toggle-add");
const addForm = document.getElementById("add-form");
const addTitle = document.getElementById("add-title");
const addUser = document.getElementById("add-user");
const addPass = document.getElementById("add-pass");
const btnAddCancel = document.getElementById("btn-add-cancel");
const toastEl = document.getElementById("toast");

let activeTab = null;
let currentGenerated = "";

function setToast(msg) {
  toastEl.textContent = msg;
}

function setPill(text, cls) {
  statusPill.textContent = text;
  statusPill.className = `pill ${cls}`;
}

function showError(message) {
  errorBox.textContent = message;
  errorBox.classList.remove("hidden");
}

function hideError() {
  errorBox.classList.add("hidden");
}

function sendBg(msg) {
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

function sendTab(tabId, msg) {
  if (usePromiseApi) {
    return api.tabs.sendMessage(tabId, msg).catch(() => null);
  }
  return new Promise((resolve) => {
    try {
      api.tabs.sendMessage(tabId, msg, (reply) => {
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

async function queryActiveTab() {
  if (usePromiseApi) {
    try {
      const tabs = await api.tabs.query({ active: true, currentWindow: true });
      return Array.isArray(tabs) ? tabs[0] : null;
    } catch (_) {
      return null;
    }
  }
  const tabs = await new Promise((resolve) => {
    try {
      api.tabs.query({ active: true, currentWindow: true }, (res) => {
        if (api.runtime.lastError) {
          resolve([]);
          return;
        }
        resolve(res || []);
      });
    } catch (_) {
      resolve([]);
    }
  });
  return Array.isArray(tabs) ? tabs[0] : null;
}

async function copyText(text, label) {
  try {
    await navigator.clipboard.writeText(text);
    setToast(`${label} copied to clipboard`);
  } catch (_) {
    setToast(`Could not copy ${label.toLowerCase()}`);
  }
}

function renderMatches(host, matches) {
  matchesSection.classList.remove("hidden");
  hostLabel.textContent = host ? `LOGINS FOR ${host.toUpperCase()}` : "MATCHING LOGINS";
  matchCount.textContent =
    matches.length === 1 ? "1 match" : `${matches.length} matches`;
  matchesList.textContent = "";

  if (matches.length === 0) {
    emptyMatches.classList.remove("hidden");
    return;
  }
  emptyMatches.classList.add("hidden");

  for (const item of matches) {
    const row = document.createElement("div");
    row.className = "match-row";

    const info = document.createElement("div");
    info.className = "match-info";
    const title = document.createElement("div");
    title.className = "match-title";
    title.textContent = item.title;
    const user = document.createElement("div");
    user.className = "match-user";
    user.textContent = item.username || item.category;
    info.append(title, user);

    const actions = document.createElement("div");
    actions.className = "match-actions";

    const fillBtn = document.createElement("button");
    fillBtn.type = "button";
    fillBtn.className = "btn btn-primary btn-xs";
    fillBtn.textContent = "Fill";
    fillBtn.addEventListener("click", () => handleAutofill(item.id));

    const userBtn = document.createElement("button");
    userBtn.type = "button";
    userBtn.className = "btn btn-ghost btn-xs";
    userBtn.textContent = "User";
    userBtn.title = "Copy username";
    userBtn.disabled = !item.username;
    userBtn.addEventListener("click", () => copyText(item.username, "Username"));

    const passBtn = document.createElement("button");
    passBtn.type = "button";
    passBtn.className = "btn btn-ghost btn-xs";
    passBtn.textContent = "Pass";
    passBtn.title = "Copy password";
    passBtn.addEventListener("click", () => handleCopyPassword(item.id));

    actions.append(fillBtn, userBtn, passBtn);
    row.append(info, actions);
    matchesList.appendChild(row);
  }
}

async function handleAutofill(entryId) {
  if (!activeTab || !activeTab.url) return;
  const resp = await sendBg({
    type: "get_credential",
    id: entryId,
    url: activeTab.url,
  });
  if (!resp || !resp.ok || !resp.data || !resp.data.credential) {
    setToast((resp && resp.error) || "Could not load credential");
    return;
  }
  const { username, password } = resp.data.credential;
  const tabResp = await sendTab(activeTab.id, {
    type: "autofill",
    username,
    password,
  });
  if (tabResp && tabResp.ok) {
    setToast("Credentials autofilled");
    setTimeout(() => window.close(), 350);
  } else {
    setToast((tabResp && tabResp.error) || "No login form detected — try Copy instead");
  }
}

async function handleCopyPassword(entryId) {
  if (!activeTab || !activeTab.url) return;
  const resp = await sendBg({
    type: "copy_credential_password",
    id: entryId,
    url: activeTab.url,
  });
  if (!resp || !resp.ok || !resp.data) {
    setToast((resp && resp.error) || "Could not copy password");
    return;
  }
  const secs = resp.data.clear_seconds || 0;
  setToast(
    secs > 0
      ? `Password copied (auto-clears in ${secs}s)`
      : "Password copied securely"
  );
}

async function generateNewPassword() {
  const resp = await sendBg({ type: "generate_password" });
  if (resp && resp.ok && resp.data && resp.data.password) {
    currentGenerated = resp.data.password;
    genValue.textContent = currentGenerated;
    genBox.classList.remove("hidden");
  } else {
    setToast((resp && resp.error) || "Generator unavailable");
  }
}

async function loadState() {
  hideError();
  activeTab = await queryActiveTab();

  const ping = await sendBg({ type: "ping" });
  if (!ping || !ping.ok || !ping.data) {
    setPill("Disconnected", "pill-err");
    showError(
      (ping && ping.error) ||
        "Could not reach MyPassKey. Open MyPassKey → Settings → Browser extension to enable and register."
    );
    return;
  }

  if (!ping.data.unlocked) {
    setPill("Vault Locked", "pill-warn");
    showError(
      `MyPassKey (${ping.data.vault_name}) is locked. Unlock MyPassKey to autofill or save logins.`
    );
    return;
  }

  setPill("Unlocked", "pill-ok");
  toolsSection.classList.remove("hidden");

  if (activeTab && typeof activeTab.id === "number") {
    const pendingResp = await sendBg({
      type: "get_pending_save",
      tabId: activeTab.id,
      url: activeTab.url || "",
    });
    if (pendingResp && pendingResp.ok && pendingResp.pending) {
      const p = pendingResp.pending;
      pendingTitle.textContent =
        p.status === "password_changed"
          ? "Update password in MyPassKey?"
          : "Save login to MyPassKey?";
      pendingMeta.textContent = `${p.host} · ${p.username || "(no username)"}`;
      btnPendingSave.textContent =
        p.status === "password_changed" ? "Update password" : "Save login";
      pendingCard.classList.remove("hidden");
    } else {
      pendingCard.classList.add("hidden");
    }
  }

  const url = (activeTab && activeTab.url) || "";
  if (!/^https?:\/\//i.test(url)) {
    matchesSection.classList.remove("hidden");
    hostLabel.textContent = "CURRENT PAGE";
    matchCount.textContent = "";
    matchesList.textContent = "";
    emptyMatches.textContent = "Autofill is available on http:// and https:// websites.";
    emptyMatches.classList.remove("hidden");
    btnToggleAdd.disabled = true;
    return;
  }

  const matchResp = await sendBg({ type: "get_matches", url });
  if (matchResp && matchResp.ok && matchResp.data) {
    renderMatches(matchResp.data.host, matchResp.data.matches || []);
  } else {
    showError((matchResp && matchResp.error) || "Could not query matching logins.");
  }
}

btnPendingSave.addEventListener("click", async () => {
  if (!activeTab) return;
  const resp = await sendBg({
    type: "confirm_pending_save",
    tabId: activeTab.id,
    url: activeTab.url || "",
  });
  if (resp && resp.ok) {
    pendingCard.classList.add("hidden");
    setToast("Saved to MyPassKey vault");
    await loadState();
  } else {
    setToast((resp && resp.error) || "Save failed");
  }
});

btnPendingDismiss.addEventListener("click", async () => {
  if (!activeTab) return;
  await sendBg({ type: "dismiss_pending_save", tabId: activeTab.id });
  pendingCard.classList.add("hidden");
  setToast("Prompt dismissed");
});

btnGen.addEventListener("click", generateNewPassword);
btnGenRegen.addEventListener("click", generateNewPassword);
btnGenCopy.addEventListener("click", async () => {
  if (!currentGenerated) return;
  const resp = await sendBg({
    type: "copy_secret",
    secret: currentGenerated,
    label: "Password",
  });
  if (resp && resp.ok && resp.data) {
    const secs = resp.data.clear_seconds || 0;
    setToast(
      secs > 0
        ? `Password copied (auto-clears in ${secs}s)`
        : "Password copied securely"
    );
  } else {
    await copyText(currentGenerated, "Password");
  }
});

btnToggleAdd.addEventListener("click", async () => {
  addForm.classList.toggle("hidden");
  if (!addForm.classList.contains("hidden") && activeTab) {
    try {
      const host = new URL(activeTab.url).hostname.replace(/^www\./, "");
      if (!addTitle.value) addTitle.value = activeTab.title || host;
    } catch (_) {}
    const fields = await sendTab(activeTab.id, { type: "read_form_fields" });
    if (fields && fields.ok) {
      if (fields.username && !addUser.value) addUser.value = fields.username;
      if (fields.password && !addPass.value) addPass.value = fields.password;
    }
    addUser.focus();
  }
});

btnAddCancel.addEventListener("click", () => {
  addForm.classList.add("hidden");
  addPass.value = "";
});

addForm.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  if (!activeTab || !activeTab.url) return;
  const password = addPass.value;
  if (!password) {
    setToast("Enter a password to save");
    return;
  }
  const resp = await sendBg({
    type: "save_login_direct",
    tabId: activeTab.id,
    url: activeTab.url,
    title: addTitle.value.trim(),
    username: addUser.value.trim(),
    password,
  });
  addPass.value = "";
  if (resp && resp.ok) {
    addForm.classList.add("hidden");
    setToast("Login saved to MyPassKey vault");
    await loadState();
  } else {
    setToast((resp && resp.error) || "Could not save login");
  }
});

loadState();
