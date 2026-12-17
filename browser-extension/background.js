/**
 * MyPassKey Browser Extension — Background Service Worker / Script
 * Bridges popup & content scripts to the MyPassKey desktop app via Native Messaging.
 */

const api = globalThis.browser ?? globalThis.chrome;
const NATIVE_HOST = "com.mypasskey.native";
const PENDING_TTL_MS = 2 * 60 * 1000;

/** @type {Map<number, { url: string, host: string, title: string, username: string, password: string, status: string, existingTitle: string | null, expiresAt: number }>} */
const pendingSaves = new Map();

function sendNative(payload) {
  return new Promise((resolve) => {
    try {
      const maybePromise = api.runtime.sendNativeMessage(NATIVE_HOST, payload, (response) => {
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
      if (maybePromise && typeof maybePromise.then === "function") {
        maybePromise
          .then((response) =>
            resolve(
              response || {
                ok: false,
                code: "empty_response",
                error: "MyPassKey Native Messaging host returned an empty response.",
              }
            )
          )
          .catch((err) =>
            resolve({
              ok: false,
              code: "native_host_error",
              error: (err && err.message) || String(err),
            })
          );
      }
    } catch (err) {
      resolve({
        ok: false,
        code: "native_host_error",
        error: (err && err.message) || String(err),
      });
    }
  });
}

function getPendingSave(tabId) {
  if (typeof tabId !== "number") return null;
  const entry = pendingSaves.get(tabId);
  if (!entry) return null;
  if (Date.now() > entry.expiresAt) {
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
  if (getPendingSave(tabId)) {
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
    refreshTabBadge(tabId, tab.url);
    const pending = getPendingSave(tabId);
    if (pending) {
      // Re-display the Save/Update banner cleanly after a post-login page redirect.
      try {
        api.tabs.sendMessage(tabId, {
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
      } catch (_) {
        // Content script may not be ready on non-web pages
      }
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

  (async () => {
    switch (msg.type) {
      case "ping": {
        sendResponse(await sendNative({ action: "ping" }));
        return;
      }

      case "get_matches": {
        sendResponse(await sendNative({ action: "get_matches", url: msg.url || "" }));
        return;
      }

      case "get_credential": {
        sendResponse(
          await sendNative({
            action: "get_credential",
            id: msg.id || "",
            url: msg.url || "",
          })
        );
        return;
      }

      case "generate_password": {
        sendResponse(await sendNative({ action: "generate_password" }));
        return;
      }

      case "login_submitted": {
        const tabId = sender.tab && sender.tab.id;
        const url = msg.url || (sender.tab && sender.tab.url) || "";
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
        const tabId = typeof msg.tabId === "number" ? msg.tabId : sender.tab && sender.tab.id;
        const pending = getPendingSave(tabId);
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
        const tabId = typeof msg.tabId === "number" ? msg.tabId : sender.tab && sender.tab.id;
        const pending = getPendingSave(tabId);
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
        const tabId = typeof msg.tabId === "number" ? msg.tabId : sender.tab && sender.tab.id;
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
        const tabId = typeof msg.tabId === "number" ? msg.tabId : sender.tab && sender.tab.id;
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
