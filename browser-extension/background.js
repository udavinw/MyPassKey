/**
 * MyPassKey Browser Extension — Background Service Worker / Script
 * Bridges popup & content scripts to the MyPassKey desktop app via Native Messaging.
 */

const usePromiseApi = typeof globalThis.browser !== "undefined";
const api = usePromiseApi ? globalThis.browser : globalThis.chrome;
const NATIVE_HOST = "com.mypasskey.native";
const PENDING_TTL_MS = 2 * 60 * 1000;

/** @type {Map<number, { url: string, host: string, title: string, username: string, password: string, status: string, existingTitle: string | null, expiresAt: number }>} */
const pendingSaves = new Map();

function sendNative(payload) {
  if (usePromiseApi) {
    return api.runtime
      .sendNativeMessage(NATIVE_HOST, payload)
      .then(
        (response) =>
          response || {
            ok: false,
            code: "empty_response",
            error: "MyPassKey Native Messaging host returned an empty response.",
          }
      )
      .catch((err) => ({
        ok: false,
        code: "native_host_error",
        error: (err && err.message) || String(err),
      }));
  }

  return new Promise((resolve) => {
    try {
      api.runtime.sendNativeMessage(NATIVE_HOST, payload, (response) => {
        const lastErr = api.runtime.lastError;
        if (lastErr) {
          resolve({
            ok: false,
            code: "native_host_error",
            error: lastErr.message || "Could not connect to MyPassKey Native Messaging host.",
          });
          return;
        }
        resolve(
          response || {
            ok: false,
            code: "empty_response",
            error: "MyPassKey Native Messaging host returned an empty response.",
          }
        );
      });
    } catch (err) {
      resolve({
        ok: false,
        code: "native_host_error",
        error: (err && err.message) || String(err),
      });
    }
  });
}

const TWO_LABEL_PUBLIC_SUFFIXES = new Set([
  "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "net.uk",
  "com.au", "net.au", "org.au", "edu.au", "gov.au",
  "co.nz", "org.nz", "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp",
  "co.kr", "or.kr", "com.br", "org.br", "net.br",
  "com.cn", "net.cn", "org.cn", "com.hk", "com.tw", "com.sg", "com.my",
  "co.in", "net.in", "org.in", "co.za", "com.mx", "com.tr", "com.ar",
  "com.ua", "co.il", "com.pl", "com.es", "com.fr", "co.id", "com.vn",
  "com.ph", "co.th", "com.sa", "com.eg", "com.ng", "co.ke", "com.pk",
  "com.bd", "com.lk", "github.io", "pages.dev", "vercel.app",
  "netlify.app", "herokuapp.com", "appspot.com", "azurewebsites.net",
  "cloudfront.net",
]);

function normalizeHost(raw) {
  if (!raw || typeof raw !== "string") return "";
  try {
    const parsed = /^https?:\/\//i.test(raw) ? new URL(raw) : new URL(`https://${raw}`);
    return parsed.hostname.toLowerCase().replace(/^www\./, "");
  } catch (_) {
    return "";
  }
}

function registrableDomain(host) {
  if (!host || host === "localhost" || !host.includes(".") || /^[0-9.:[\]]+$/.test(host)) {
    return "";
  }
  const labels = host.split(".").filter(Boolean);
  if (labels.length < 2) return "";
  const lastTwo = `${labels[labels.length - 2]}.${labels[labels.length - 1]}`;
  if (TWO_LABEL_PUBLIC_SUFFIXES.has(lastTwo)) {
    return labels.length >= 3 ? `${labels[labels.length - 3]}.${lastTwo}` : "";
  }
  return lastTwo;
}

function isSameSite(pendingHostOrUrl, tabUrl) {
  const a = normalizeHost(pendingHostOrUrl);
  const b = normalizeHost(tabUrl);
  if (!a || !b) return false;
  if (a === b) return true;
  const domA = registrableDomain(a);
  const domB = registrableDomain(b);
  return Boolean(domA && domA === domB);
}

function sendTabMessageSafe(tabId, message) {
  try {
    if (usePromiseApi) {
      api.tabs.sendMessage(tabId, message).catch(() => {});
    } else {
      api.tabs.sendMessage(tabId, message, () => {
        // Consume chrome.runtime.lastError silently when tab has no content script.
        void api.runtime.lastError;
      });
    }
  } catch (_) {
    // Ignore inaccessible or closed tabs
  }
}

function getPendingSave(tabId, currentUrl) {
  if (typeof tabId !== "number") return null;
  const entry = pendingSaves.get(tabId);
  if (!entry) return null;
  if (Date.now() > entry.expiresAt) {
    pendingSaves.delete(tabId);
    return null;
  }
  if (currentUrl && !isSameSite(entry.host || entry.url, currentUrl)) {
    pendingSaves.delete(tabId);
    return null;
  }
  return entry;
}

function setBadge(tabId, text, color) {
  if (!api.action || typeof tabId !== "number") return;
  try {
    api.action.setBadgeText({ tabId, text });
    if (color) {
      api.action.setBadgeBackgroundColor({ tabId, color });
    }
  } catch (_) {
    // Ignore tabs closed mid-update
  }
}

async function refreshTabBadge(tabId, url) {
  if (typeof tabId !== "number" || !url || !/^https?:\/\//i.test(url)) {
    setBadge(tabId, "", "#6366F1");
    return;
  }
  if (getPendingSave(tabId, url)) {
    setBadge(tabId, "+", "#10B981");
    return;
  }
  const resp = await sendNative({ action: "get_matches", url });
  if (resp && resp.ok && resp.data && Array.isArray(resp.data.matches)) {
    const count = resp.data.matches.length;
    setBadge(tabId, count > 0 ? String(Math.min(count, 99)) : "", "#6366F1");
  } else {
    setBadge(tabId, "", "#6366F1");
  }
}

api.tabs.onRemoved.addListener((tabId) => {
  pendingSaves.delete(tabId);
});

api.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
  if (changeInfo.status === "complete" && tab && tab.url) {
    const pending = getPendingSave(tabId, tab.url);
    refreshTabBadge(tabId, tab.url);
    if (pending) {
      // Re-display the Save/Update banner cleanly only on the same site after a login redirect.
      sendTabMessageSafe(tabId, {
        type: "show_save_banner",
        pending: {
          url: pending.url,
          host: pending.host,
          title: pending.title,
          username: pending.username,
          status: pending.status,
          existingTitle: pending.existingTitle,
        },
      });
    }
  }
});

api.tabs.onActivated.addListener(async ({ tabId }) => {
  try {
    const tab = await api.tabs.get(tabId);
    if (tab && tab.url) {
      refreshTabBadge(tabId, tab.url);
    }
  } catch (_) {
    // Ignore inaccessible tabs
  }
});

api.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  if (!msg || typeof msg.type !== "string") return false;
  const isFromContentScript = Boolean(sender && sender.tab);

  (async () => {
    switch (msg.type) {
      case "ping": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(await sendNative({ action: "ping" }));
        return;
      }

      case "get_matches": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(await sendNative({ action: "get_matches", url: msg.url || "" }));
        return;
      }

      case "get_credential": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(
          await sendNative({
            action: "get_credential",
            id: msg.id || "",
            url: msg.url || "",
          })
        );
        return;
      }

      case "copy_credential_password": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(
          await sendNative({
            action: "copy_credential_password",
            id: msg.id || "",
            url: msg.url || "",
          })
        );
        return;
      }

      case "copy_secret": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(
          await sendNative({
            action: "copy_secret",
            secret: msg.secret || "",
            label: msg.label || "Password",
          })
        );
        return;
      }

      case "generate_password": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        sendResponse(await sendNative({ action: "generate_password" }));
        return;
      }

      case "login_submitted": {
        const tabId = sender.tab && sender.tab.id;
        // Prefer browser-trusted sender.tab.url over content-script-supplied msg.url.
        const url = (sender.tab && sender.tab.url) || msg.url || "";
        const username = (msg.username || "").trim();
        const password = msg.password || "";
        const title = (msg.title || "").trim();
        if (!url || !password) {
          sendResponse({ ok: false, ignored: true });
          return;
        }
        const check = await sendNative({
          action: "check_saved",
          url,
          username,
          password,
        });
        if (!check || !check.ok || !check.data) {
          sendResponse(check || { ok: false });
          return;
        }
        const { status, host, existing_title: existingTitle } = check.data;
        if (status === "already_saved") {
          if (typeof tabId === "number") pendingSaves.delete(tabId);
          sendResponse({ ok: true, prompt: false, status });
          return;
        }
        const entry = {
          url,
          host: host || "",
          title: existingTitle || title || host || "",
          username,
          password,
          status,
          existingTitle: existingTitle || null,
          expiresAt: Date.now() + PENDING_TTL_MS,
        };
        if (typeof tabId === "number") {
          pendingSaves.set(tabId, entry);
          setBadge(tabId, "+", "#10B981");
        }
        sendResponse({
          ok: true,
          prompt: true,
          pending: {
            url: entry.url,
            host: entry.host,
            title: entry.title,
            username: entry.username,
            status: entry.status,
            existingTitle: entry.existingTitle,
          },
        });
        return;
      }

      case "get_pending_save": {
        const tabId = isFromContentScript
          ? sender.tab.id
          : typeof msg.tabId === "number"
            ? msg.tabId
            : null;
        const tabUrl = isFromContentScript ? sender.tab.url : msg.url || "";
        const pending = getPendingSave(tabId, tabUrl);
        if (!pending) {
          sendResponse({ ok: true, pending: null });
          return;
        }
        sendResponse({
          ok: true,
          pending: {
            url: pending.url,
            host: pending.host,
            title: pending.title,
            username: pending.username,
            status: pending.status,
            existingTitle: pending.existingTitle,
          },
        });
        return;
      }

      case "confirm_pending_save": {
        const tabId = isFromContentScript
          ? sender.tab.id
          : typeof msg.tabId === "number"
            ? msg.tabId
            : null;
        const tabUrl = isFromContentScript ? sender.tab.url : msg.url || "";
        const pending = getPendingSave(tabId, tabUrl);
        if (!pending) {
          sendResponse({ ok: false, error: "Pending login expired. Submit the form again." });
          return;
        }
        const saveResp = await sendNative({
          action: "save_login",
          url: pending.url,
          title: (msg.title || pending.title || "").trim(),
          username: (msg.username !== undefined ? msg.username : pending.username).trim(),
          password: pending.password,
        });
        if (saveResp && saveResp.ok) {
          pendingSaves.delete(tabId);
          refreshTabBadge(tabId, pending.url);
        }
        sendResponse(saveResp);
        return;
      }

      case "save_login_direct": {
        if (isFromContentScript) {
          sendResponse({ ok: false, code: "forbidden", error: "Popup-only action." });
          return;
        }
        const tabId = typeof msg.tabId === "number" ? msg.tabId : null;
        const saveResp = await sendNative({
          action: "save_login",
          url: msg.url || "",
          title: (msg.title || "").trim(),
          username: (msg.username || "").trim(),
          password: msg.password || "",
        });
        if (saveResp && saveResp.ok && typeof tabId === "number") {
          pendingSaves.delete(tabId);
          refreshTabBadge(tabId, msg.url || "");
        }
        sendResponse(saveResp);
        return;
      }

      case "dismiss_pending_save": {
        const tabId = isFromContentScript
          ? sender.tab.id
          : typeof msg.tabId === "number"
            ? msg.tabId
            : null;
        if (typeof tabId === "number") {
          pendingSaves.delete(tabId);
          try {
            const tab = await api.tabs.get(tabId);
            if (tab && tab.url) refreshTabBadge(tabId, tab.url);
          } catch (_) {
            // Ignore closed tabs
          }
        }
        sendResponse({ ok: true });
        return;
      }

      default:
        sendResponse({ ok: false, error: `Unknown message type: ${msg.type}` });
    }
  })();

  return true; // Keep message channel open for async sendResponse
});
