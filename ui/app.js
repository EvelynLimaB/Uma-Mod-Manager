// UI wiring. In the native window these calls reach the Rust core; in a plain
// browser there is no bridge, so `?mock=1` substitutes one for automated checks.
//
// Every string that comes from the catalogue or the library is escaped before it
// touches innerHTML: a mod name is data, never markup.

const fallbackMods = [
  { id: "gamebanana-638345", name: "dad rudolf glasses on", version: "1576962", source: "gamebanana", state: "ready", enabled: true, bytes: 20971520 },
  { id: "local-01", name: "Alternative home background", version: "1.0.0", source: "local", state: "needs prepare", enabled: false, bytes: 1048576 },
];

let state = {
  mods: fallbackMods,
  profiles: ["Default"],
  profile: "Default",
  totalBytes: 0,
  cacheBytes: 0,
  pending: 0,
  activeTargets: 0,
  running: false,
  launchAnyway: false,
  gameFound: false,
  updates: [],
  manager: "",  dat: "",
  search: "",
  selectedId: null,
  discoverPage: 1,
  discoverEntries: [],
  discoverFull: false,
  showNsfw: false,
  category: "",
  thumbs: {},
};

const pending = new Map();
let nextId = 1;
// The first load tries to find the game once, so a new user does not have to click
// "Find game" for something the program can do itself.
let detectAttempted = false;
let discoverRequest = 0;

function bridged() {
  return Boolean(window.ipc && window.ipc.postMessage);
}

function escapeHtml(value) {
  return String(value ?? "").replace(/[&<>"']/g, (character) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[character]));
}

function formatBytes(bytes) {
  const value = Number(bytes) || 0;
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(0)} KB`;
  if (value < 1024 * 1024 * 1024) return `${(value / 1024 / 1024).toFixed(1)} MB`;
  return `${(value / 1024 / 1024 / 1024).toFixed(2)} GB`;
}

function call(cmd, args = {}) {
  if (!bridged()) return Promise.resolve(null);
  const id = nextId++;
  return new Promise((resolve) => {
    pending.set(id, resolve);
    window.ipc.postMessage(JSON.stringify({ id, cmd, args }));
  });
}

window.__ummlReply = (payload) => {
  const resolve = pending.get(payload.id);
  if (resolve) {
    pending.delete(payload.id);
    resolve(payload);
  }
};

// ---------------------------------------------------------------------------
// A stand-in bridge for automated checks: `index.html?mock=1` exercises the page
// logic (checks, buttons, error paths) without the native window. Gated by the
// query parameter; never active in the app.
// ---------------------------------------------------------------------------
if (new URLSearchParams(location.search).has("mock")) {
  let mockTheme = "dark";
  const entries = [
    { id: 638345, name: "dad rudolf glasses on", author: "tatara_hisoka", downloads: 0, category: "Skins", nsfw: false, thumbnail: "https://images.gamebanana.com/img/ss/mods/dad.jpg" },
    { id: 697659, name: "Sukumizu Bikini Bottom Style", author: "Shibiko", downloads: 0, category: "Skins", nsfw: false, thumbnail: "https://images.gamebanana.com/img/ss/mods/suku.jpg" },
    { id: 700001, name: "sensitive bath scene", author: "someone", downloads: 0, category: "UI", nsfw: true, thumbnail: "https://images.gamebanana.com/img/ss/mods/r18.jpg" },
  ];
  const mockFiles = {
    638345: [{ id: 1576962, name: "dad_rudolf.zip", size: 10485760, url: "" }],
    697659: [
      { id: 900001, name: "sukumizu.zip", size: 5242880, url: "" },
      { id: 900002, name: "sukumizu_alt.zip", size: 6291456, url: "" },
    ],
  };
  window.ipc = {
    postMessage(raw) {
      const request = JSON.parse(raw);
      let data = {};
      let ok = true;
      if (request.cmd === "library_summary") {
        data = {
          profiles: state.profiles, profile: state.profile,
          mods: state.mods.map((mod) => ({
            ...mod,
            conflict: mod.id === "local-01",
            submission: mod.submission ?? (mod.id === "gamebanana-638345" ? 638345 : null),
          })),
          total_bytes: state.mods.reduce((sum, mod) => sum + (mod.bytes || 0), 0),
          cache_bytes: state.totalBytes,
          pending: state.mods.filter((mod) => mod.enabled).length,
          active_targets: state.mods.filter((mod) => mod.enabled).length,
          game_found: state.gameFound, manager: "C:/mock/UMML Manager",
        };
      } else if (request.cmd === "settings_get") {
        data = { dat_path: state.dat, meta_path: "", theme: mockTheme, manager: "C:/mock/UMML Manager" };
      } else if (request.cmd === "addons") {
        data = {
          found: true,
          game: "D:/SteamLibrary/.../UmamusumePrettyDerby",
          addons: [{
            name: "Hachimi Edge",
            kind: "loader DLL",
            markers: ["cri_mana_vpx.dll", "hachimi/config.json"],
          }],
          notes: [],
        };
      } else if (request.cmd === "detect") {
        state.gameFound = true;
        state.dat = "D:/SteamLibrary/.../Persistent/dat";
        data = { found: true, game: "D:/SteamLibrary/.../UmamusumePrettyDerby", dat_path: state.dat, meta_path: "D:/.../meta", source: "Steam library D:\\SteamLibrary" };
      } else if (request.cmd === "enable") {
        const row = state.mods.find((mod) => mod.id === request.args.id);
        if (row) row.enabled = request.args.enabled;
        data = { enabled: request.args.enabled };
      } else if (request.cmd === "delete") {
        state.mods = state.mods.filter((mod) => mod.id !== request.args.id);
        data = { id: request.args.id, freed_bytes: 20971520 };
      } else if (request.cmd === "import") {
        state.mods.push({ id: "imported", name: "Imported mod", version: "1.0", source: "local", state: "ready", enabled: true, bytes: 4194304 });
        data = { id: "imported", name: "Imported mod", version: "1.0", targets: 3, unmapped: 0 };
      } else if (request.cmd === "files") {
        data = mockFiles[request.args.id] || [];
      } else if (request.cmd === "discover") {
        // Recorded so a browser check can prove the page forwards the typed
        // term instead of calling discover with an empty query.
        window.__lastDiscover = request.args || {};
        data =
          (request.args.page || 1) > 1
            ? []
            : [
                ...entries,
                ...Array.from({ length: 22 }, (_, index) => ({
                  id: 900000 + index,
                  name: `filler ${index + 1}`,
                  author: "test",
                  downloads: 0,
                  category: "Skins",
                  nsfw: false,
                  thumbnail: null,
                })),
              ];
      } else if (request.cmd === "prepare") {
        data = { id: request.args.id, targets: ["a", "b"], unmapped: [], not_bundles: [] };
      } else if (request.cmd === "thumb") {
        const svg =
          '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180">' +
          '<rect width="320" height="180" fill="#1b2733"/>' +
          '<text x="18" y="104" fill="#3ee08f" font-family="sans-serif" font-size="22">cover</text></svg>';
        data = { name: null, dataUrl: "data:image/svg+xml;utf8," + encodeURIComponent(svg) };
      } else if (request.cmd === "install") {
        state.mods.push({ id: "dad-rudolf", name: "dad rudolf glasses on", version: "0", source: "gamebanana", state: "ready", enabled: true, bytes: 31457280, submission: request.args.id });
        data = { id: "dad-rudolf", version: "0", targets: 4, unmapped: 0 };
      } else if (request.cmd === "update") {
        data = { id: "dad-rudolf", version: "1", targets: 4, replaced_versions: ["0"], submission: request.args.id };
      } else if (request.cmd === "updates") {
        data = state.mods.some((mod) => mod.id === "gamebanana-638345")
          ? [{ id: "gamebanana-638345", name: "dad rudolf glasses on", submission: 638345, current_file: 1, latest_file: 2, file_name: "dad_rudolf_v2.zip" }]
          : [];
      } else if (request.cmd === "launch") {
        window.__lastLaunch = request.args || {};
        data = { app_id: "3224770", via: "steam", started: true };
      } else if (request.cmd === "plan") {
        data = {
          profile: request.args.profile,
          claims: [
            { target: "3G/3GKR4DTP2DFQK44UMBAYGQYEZHSTBSTI", mod_id: "gamebanana-638345", version: "1576962", assets: ["/chara/chr1063/body/tex.png"] },
            { target: "75/75TZACJMJAYA7LJYIVIQVALEDQKQQBHM", mod_id: "gamebanana-638345", version: "1576962", assets: ["/chara/chr1063/head/tex.png"] },
          ],
          blockers: [],
        };
      } else if (request.cmd === "apply") {
        data = { installed: 4, restored: 0, unchanged: 0 };
      } else if (request.cmd === "status") {
        data = { running: state.running, active_targets: state.mods.filter((mod) => mod.enabled).length };
      } else if (request.cmd === "restore") {
        window.__lastRestore = request.args || {};
        data = { restored: 2, installed: 0, unchanged: 0, recovered: 0 };
      } else if (request.cmd === "usage") {
        data = [{ id: "orphan", sources_bytes: 1024, prepared_bytes: 2048, registered: false }];      } else if (request.cmd === "clean") {
        data = { removed: 1, freed_bytes: 3072 };
      } else if (request.cmd === "profile_create") {
        state.profiles.push(request.args.name);
        data = { name: request.args.name };
      } else if (request.cmd === "pick_folder") {
        data = { path: "C:/mock/mod-folder" };
      } else if (request.cmd === "pick_archive") {
        data = { path: "C:/mock/mod.zip" };
      } else if (request.cmd === "settings_set") {
        if (request.args.theme) mockTheme = request.args.theme;
        data = request.args;
      } else {
        ok = false;
        data = { error: `mock has no ${request.cmd}` };
      }
      setTimeout(() => window.__ummlReply({ id: request.id, ok, data, error: ok ? undefined : data.error }), 30);
    },
  };
}

// ---------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------
const rows = document.getElementById("mod-rows");
const profileSelect = document.getElementById("profile-select");
const profilePill = document.getElementById("profile-pill");
const empty = document.getElementById("library-empty");

function renderProfileIdentity() {
  const name = state.profile;
  profilePill.textContent = `Profile: ${name}`;
  profilePill.title = profilePill.textContent;

  let hash = 0;
  if (name !== "Default") {
    for (let i = 0; i < name.length; i++) {
      hash = (Math.imul(hash, 31) + name.charCodeAt(i)) | 0;
    }
  }
  document.documentElement.dataset.profileColor = ["mint", "rose", "violet", "gold"][hash & 3];
}

function visibleMods() {
  const needle = state.search.trim().toLowerCase();
  if (!needle) return state.mods;
  return state.mods.filter((mod) =>
    `${mod.name} ${mod.id} ${mod.source}`.toLowerCase().includes(needle));
}

function renderMods() {
  rows.innerHTML = "";
  const mods = visibleMods();
  empty.hidden = state.mods.length > 0;
  if (!mods.length && state.mods.length) {
    const row = document.createElement("tr");
    row.innerHTML = `<td colspan="6" class="note">No mod matches “${escapeHtml(state.search)}”. <button type="button" class="button clear-search">Clear search</button></td>`;
    row.querySelector(".clear-search").addEventListener("click", () => {
      const input = document.getElementById("library-search");
      input.value = "";
      state.search = "";
      renderMods();
      input.focus();
    });
    rows.appendChild(row);
  }
  for (const mod of mods) {
    const row = document.createElement("tr");
    row.dataset.id = mod.id;
    row.classList.toggle("selected", mod.id === state.selectedId);
    row.classList.toggle("disabled", !mod.enabled);
    row.innerHTML = `
      <td class="check"><input type="checkbox" ${mod.enabled ? "checked" : ""} aria-label="Enable ${escapeHtml(mod.name)}"></td>
      <td title="${escapeHtml(mod.name)}"><button type="button" class="row-open" aria-label="Show details for ${escapeHtml(mod.name)}">${escapeHtml(mod.name)}</button></td>
      <td>${escapeHtml(mod.version)}</td>
      <td>${escapeHtml(mod.source)}</td>
      <td class="numeric">${formatBytes(mod.bytes)}</td>
      <td class="state ${mod.state === "ready" ? "" : "warn"}">${escapeHtml(mod.state)}${
        mod.conflict
          ? ' <span class="badge warn" title="another enabled mod writes the same target">conflict</span>'
          : ""
      }${state.updates.some((update) => update.id === mod.id)
          ? ' <span class="badge warn" title="the catalogue has a newer file">update</span>'
          : ""}</td>`;
    row.querySelector("input").addEventListener("click", (event) => {
      event.stopPropagation();
      toggleMod(mod.id, event.target.checked);
    });
    row.addEventListener("click", () => select(mod.id));
    rows.appendChild(row);
  }
  const toggleAll = document.getElementById("toggle-all");
  toggleAll.checked = state.mods.length > 0 && state.mods.every((mod) => mod.enabled);
  toggleAll.indeterminate = !toggleAll.checked && state.mods.some((mod) => mod.enabled);

  const enabled = state.mods.filter((mod) => mod.enabled).length;
  document.getElementById("storage").textContent =
    `${enabled}/${state.mods.length} enabled · ${formatBytes(state.totalBytes)}`;
  document.getElementById("storage-detail").textContent =
    `${state.mods.length} mod(s), ${formatBytes(state.totalBytes)} on disk` +
    (state.cacheBytes ? `, download cache ${formatBytes(state.cacheBytes)}` : "");
  renderPending();
}

// The checkbox changes the profile, not the game. Saying so on the button is the
// difference between "nothing happened" and "N changes waiting".
function renderPending() {
  const apply = document.getElementById("apply");
  const pending = state.pending || 0;
  apply.textContent = pending
    ? `Apply ${pending} change${pending === 1 ? "" : "s"}`
    : "Apply profile";
  apply.disabled = pending === 0;
  apply.title = pending
    ? "Write these changes to the game"
    : "Nothing to apply: the game already has this profile";

  const restore = document.getElementById("restore");
  const active = state.activeTargets || 0;
  restore.disabled = active === 0;
  restore.textContent = restoreArmed ? "Confirm: restore" : "Restore vanilla";
  restore.title = active
    ? `${active} file(s) this manager owns in the game`
    : "Nothing to restore: the game has none of this manager's files";
}

// Restore is destructive in the same way Remove is: two clicks, and it reverts
// itself if the second one does not come.
let restoreArmed = false;
let restoreTimer = null;

function armRestore() {
  restoreArmed = true;
  renderPending();
  if (restoreTimer) clearTimeout(restoreTimer);
  restoreTimer = setTimeout(() => {
    restoreArmed = false;
    renderPending();
  }, 4000);
}

function select(id) {
  const mod = state.mods.find((item) => item.id === id);
  state.selectedId = mod ? id : null;
  for (const row of rows.querySelectorAll("tr")) {
    const selected = Boolean(mod) && row.dataset.id === id;
    row.classList.toggle("selected", selected);
    if (selected) row.setAttribute("aria-current", "true");
    else row.removeAttribute("aria-current");
  }
  document.getElementById("detail-title").textContent = mod ? mod.name : "Select a mod";
  document.getElementById("detail-meta").textContent = mod
    ? `${mod.source} · ${mod.id} · v${mod.version} · ${formatBytes(mod.bytes)}`
    : "";
  document.getElementById("detail-note").textContent = mod
    ? (mod.enabled
        ? "Enabled in this profile: its targets are part of the next apply."
        : "Disabled in this profile: its targets are left alone by the next apply.")
    : "";
  document.getElementById("remove").disabled = !mod;
  // A mod whose preparation failed (rotated metadata key, a bad bundle) can be
  // retried here instead of being unstuck only from a terminal.
  document.getElementById("prepare").hidden = !mod || mod.state !== "needs prepare";

  const available = mod && state.updates.find((update) => update.id === mod.id);
  const updateButton = document.getElementById("update");
  updateButton.hidden = !available;
  if (available) {
    updateButton.title = `the catalogue has a newer file: ${available.file_name}`;
  }
  resetRemove();
}

function resultText(message) {
  document.getElementById("result").textContent = message;
  logLine(message);
}

// One line per action, kept short: the footer says what just happened, the list
// remembers the last twenty things so a failure is not overwritten by the next one.
function logLine(message) {
  const list = document.getElementById("activity-list");
  if (!list || !message) return;
  const item = document.createElement("li");
  item.textContent = `${new Date().toLocaleTimeString()} · ${message}`;
  list.prepend(item);
  while (list.children.length > 20) list.lastChild.remove();
}

// Queued installs/updates report progress as job events; the reply that starts
// the job already resolved the click. A missing card means the user moved on.
function applyJobEvent(event) {
  if (!event) return;
  const updateButton = document.querySelector(`[data-update="${event.mod_id}"]`);
  const installButton = document.querySelector(`[data-install="${event.mod_id}"]`);
  const button = installButton || updateButton;
  const updating = Boolean(updateButton);
  const card = button ? button.closest(".card") : null;
  const note = (text) => {
    if (!card) return;
    let line = card.querySelector("[data-note]");
    if (!line) {
      line = document.createElement("p");
      line.className = "meta";
      line.dataset.note = "1";
      card.appendChild(line);
    }
    line.textContent = text;
  };
  if (!button) {
    if (event.state === "done") load();
    return;
  }
  const resetButton = () => {
    button.disabled = false;
    button.textContent = updating ? "Update" : "Install";
  };
  if (event.state === "queued") {
    button.disabled = true;
    note("queued…");
  } else if (event.state === "downloading") {
    const total = Number(event.total) || 0;
    const received = Number(event.received) || 0;
    const percent = total > 0 ? ` (${Math.floor((received * 100) / total)}%)` : "";
    note(`downloading ${formatBytes(received)}${total ? ` / ${formatBytes(total)}` : ""}${percent}…`);
  } else if (event.state === "importing") {
    note("importing…");
  } else if (event.state === "preparing") {
    note("preparing…");
  } else if (event.state === "done") {
    const reply = event.reply || {};
    button.disabled = false;
    button.textContent = updating ? "updated" : "installed";
    note(
      updating
        ? `${reply.id} v${reply.version} — ${reply.targets} target(s); replaced ${(reply.replaced_versions || []).join(", ") || "nothing"}`
        : `${reply.id} v${reply.version} — ${reply.targets} target(s), enabled`
    );
    load();
  } else if (event.state === "failed") {
    resetButton();
    note(`failed: ${event.error}`);
  } else if (event.state === "cancelled") {
    resetButton();
    note("cancelled");
  }
}

// The page is told about things it did not ask for, such as a dropped file.
window.__ummlNotify = (payload) => {
  if (!payload) return;
  if (payload.action === "job") {
    applyJobEvent(payload.event);
    return;
  }
  if (payload.action === "import") {
    const reply = payload.reply || {};
    if (reply.ok) {
      const data = reply.data || {};
      resultText(`imported ${data.id} — ${data.targets} target(s), ${data.unmapped} unmapped`);
    } else {
      resultText(`import failed: ${reply.error || "unknown error"}`);
    }
    load();
  }
};

async function toggleMod(id, enabled) {
  const response = await call("enable", { profile: state.profile, id, enabled });
  if (!response || !response.ok) {
    resultText(`failed: ${response ? response.error : "no bridge"}`);
    await load();
    return;
  }
  const mod = state.mods.find((item) => item.id === id);
  if (mod) mod.enabled = enabled;
  await load();
}

document.getElementById("toggle-all").addEventListener("change", async (event) => {
  const wanted = event.target.checked;
  for (const mod of state.mods) {
    if (mod.enabled !== wanted) {
      mod.enabled = wanted;
      await call("enable", { profile: state.profile, id: mod.id, enabled: wanted });
    }
  }
  await load();
});

// Keyboard is not a decoration: a user coming from another manager expects these.
document.addEventListener("keydown", (event) => {
  const typing = ["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement.tagName);
  if (event.ctrlKey && event.key.toLowerCase() === "a" && !typing) {
    event.preventDefault();
    document.getElementById("toggle-all").click();
    return;
  }
  if (event.ctrlKey && event.key.toLowerCase() === "f") {
    event.preventDefault();
    document.getElementById("library-search").focus();
    return;
  }
  if (event.key === "Delete" && state.selectedId && !typing) {
    event.preventDefault();
    document.getElementById("remove").click();
    return;
  }
  if (event.key === " " && state.selectedId && !typing) {
    event.preventDefault();
    const row = [...rows.querySelectorAll("tr")].find((item) => item.dataset.id === state.selectedId);
    const box = row && row.querySelector("input[type=checkbox]");
    if (box) box.click();
  }
});

document.getElementById("library-search").addEventListener("input", (event) => {
  state.search = event.target.value;
  renderMods();
});

profileSelect.addEventListener("change", async (event) => {
  state.profile = event.target.value;
  renderProfileIdentity();
  state.selectedId = null;
  await load();
});

document.getElementById("profile-new").addEventListener("click", () => {
  const row = document.getElementById("profile-new-row");
  row.hidden = false;
  document.getElementById("profile-name").focus();
});

document.getElementById("profile-cancel").addEventListener("click", () => {
  document.getElementById("profile-new-row").hidden = true;
  document.getElementById("profile-name").value = "";
});

document.getElementById("profile-create").addEventListener("click", async () => {
  const name = document.getElementById("profile-name").value.trim();
  if (!name) {
    resultText("a profile needs a name");
    return;
  }
  const response = await call("profile_create", { name });
  if (!response || !response.ok) {
    resultText(`failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  document.getElementById("profile-new-row").hidden = true;
  document.getElementById("profile-name").value = "";
  state.profile = name;
  await load();
  resultText(`profile ${name} created`);
});

// Remove is destructive, so it takes two clicks. A modal is one more thing that
// can fail to load; a second click is honest and reversible until then.
let removeArmed = false;
let removeTimer = null;

function resetRemove() {
  removeArmed = false;
  document.getElementById("remove").textContent = "Remove";
  document.getElementById("remove").classList.add("danger");
  if (removeTimer) clearTimeout(removeTimer);
}

document.getElementById("prepare").addEventListener("click", async () => {
  if (!state.selectedId) return;
  const id = state.selectedId;
  const button = document.getElementById("prepare");
  button.disabled = true;
  button.textContent = "preparing…";
  const response = await call("prepare", { id });
  button.disabled = false;
  button.textContent = "Prepare";
  if (!response || !response.ok) {
    resultText(`prepare failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  const targets = (response.data.targets || []).length;
  resultText(`prepared ${id} — ${targets} target(s), ${(response.data.unmapped || []).length} unmapped`);
  await load();
});

document.getElementById("update").addEventListener("click", async () => {
  const available = state.updates.find((update) => update.id === state.selectedId);
  if (!available) {
    resultText("no update available for this mod");
    return;
  }
  const button = document.getElementById("update");
  button.disabled = true;
  button.textContent = "updating…";
  const response = await call("update", {
    id: available.submission,
    fileId: available.latest_file,
  });
  button.disabled = false;
  button.textContent = "Update mod";
  if (!response || !response.ok) {
    resultText(`update failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  const data = response.data;
  resultText(`updated ${data.id} to v${data.version} — ${data.targets} target(s)`);
  await load();
});

document.getElementById("remove").addEventListener("click", async () => {
  if (!state.selectedId) {
    resultText("select a mod first");
    return;
  }
  if (!removeArmed) {
    removeArmed = true;
    const button = document.getElementById("remove");
    button.textContent = "Confirm: delete files";
    button.classList.remove("danger");
    removeTimer = setTimeout(resetRemove, 4000);
    return;
  }
  const id = state.selectedId;
  resetRemove();
  const response = await call("delete", { id });
  if (!response || !response.ok) {
    resultText(`failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  resultText(`${id} deleted — ${formatBytes(response.data.freed_bytes)} freed`);
  state.selectedId = null;
  await load();
});

async function doImport(which) {
  const picked = await call(which);
  if (!picked || !picked.ok || !picked.data.path) return;
  const button = document.getElementById(which === "pick_folder" ? "import-folder" : "import-archive");
  const label = button.textContent;
  button.disabled = true;
  button.textContent = "importing…";
  const response = await call("import", { path: picked.data.path });
  button.disabled = false;
  button.textContent = label;
  if (!response || !response.ok) {
    resultText(`import failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  const data = response.data;
  resultText(`${data.id} imported — ${data.targets} target(s), ${data.unmapped} unmapped`);
  await load();
}

document.getElementById("import-folder").addEventListener("click", () => doImport("pick_folder"));
document.getElementById("import-archive").addEventListener("click", () => doImport("pick_archive"));

// ---------------------------------------------------------------------------
// Plan and apply
// ---------------------------------------------------------------------------
function renderPlan(data) {
  const blockers = data.blockers || [];
  const claims = data.claims || [];
  resultText(`${claims.length} claim(s), ${blockers.length} blocker(s)`);

  document.getElementById("conflict-note").textContent = blockers.length
    ? blockers.join(" · ")
    : `${claims.length} target(s) will be installed by ${data.profile}.`;

  const table = document.getElementById("conflict-rows");
  table.innerHTML = "";
  for (const claim of claims) {
    const asset = claim.assets && claim.assets.length
      ? `<br><small class="meta">${escapeHtml(claim.assets[0])}${claim.assets.length > 1 ? ` (+${claim.assets.length - 1})` : ""}</small>`
      : "";
    const row = document.createElement("tr");
    row.innerHTML = `<td>${escapeHtml(claim.target)}${asset}</td><td>${escapeHtml(claim.mod_id)}</td><td>${escapeHtml(claim.version)}</td>`;
    table.appendChild(row);
  }
  if (!claims.length) {
    const row = document.createElement("tr");
    row.innerHTML = `<td colspan="3" class="note">Nothing enabled in this profile.</td>`;
    table.appendChild(row);
  }
  return blockers.length;
}

document.getElementById("plan-button").addEventListener("click", async () => {
  const response = await call("plan", { profile: state.profile });
  if (!response || !response.ok) {
    resultText(response ? response.error : "no bridge");
    return;
  }
  renderPlan(response.data);
});

document.getElementById("restore").addEventListener("click", async () => {
  if (!state.dat) {
    resultText("the game was not found; use Find game in Settings");
    return;
  }
  if (!restoreArmed) {
    armRestore();
    resultText("click again to restore every file this manager owns");
    return;
  }
  restoreArmed = false;
  renderPending();
  const button = document.getElementById("restore");
  button.disabled = true;
  button.textContent = "restoring…";
  const response = await call("restore", { dat: state.dat, profile: state.profile });
  if (!response || !response.ok) {
    button.textContent = "Restore vanilla";
    renderPending();
    resultText(`restore failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  const data = response.data;
  button.textContent = "Restore vanilla";
  resultText(`restored ${data.restored} file(s) — the game is vanilla again`);
  await load();
});

document.getElementById("apply").addEventListener("click", async () => {  if (!state.dat) {
    resultText("the game was not found; use Find game in Settings");
    return;
  }
  const plan = await call("plan", { profile: state.profile });
  if (!plan || !plan.ok) {
    resultText(`failed: ${plan ? plan.error : "no bridge"}`);
    return;
  }
  const blockers = renderPlan(plan.data);
  if (blockers) {
    resultText(`${blockers} blocker(s): fix them before applying`);
    return;
  }
  if (!plan.data.claims.length) {
    resultText("nothing to apply: no mod is enabled in this profile");
    return;
  }

  const button = document.getElementById("apply");
  const changes = state.pending || 0;
  button.disabled = true;
  button.textContent = changes ? `Applying ${changes} change${changes === 1 ? "" : "s"}…` : "applying…";
  const response = await call("apply", { dat: state.dat, profile: state.profile });
  button.disabled = false;
  button.textContent = "Apply profile";
  if (!response || !response.ok) {
    resultText(`failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  const data = response.data;
  resultText(`installed ${data.installed}, restored ${data.restored}, unchanged ${data.unchanged}`);
});

document.getElementById("clean").addEventListener("click", async () => {
  const response = await call("clean");
  if (!response || !response.ok) {
    resultText(`failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  resultText(`${response.data.removed} orphan(s) removed — ${formatBytes(response.data.freed_bytes)} freed`);
  await load();
});

// ---------------------------------------------------------------------------
// Discover
// ---------------------------------------------------------------------------
async function loadDiscover() {
  const list = document.getElementById("discover-list");
  const query = document.getElementById("discover-query").value;
  const sort = document.getElementById("discover-sort").value;
  const request = ++discoverRequest;
  list.setAttribute("aria-busy", "true");
  list.textContent = "loading…";
  const perPage = 24;
  const response = await call("discover", {
    page: state.discoverPage,
    perPage,
    query,
    sort,
  });
  // A slow reply must not replace the results of a newer query.
  if (request !== discoverRequest) return;
  list.removeAttribute("aria-busy");
  if (!response || !response.ok) {
    showDiscoverMessage(
      response ? `failed: ${response.error}` : "no bridge",
      "Try again",
      () => loadDiscover()
    );
    return;
  }
  const entries = response.data || [];
  state.discoverEntries = entries;
  state.discoverFull = entries.length >= perPage;
  fillCategories(entries);
  renderDiscover();
  document.getElementById("discover-page").textContent = `page ${state.discoverPage}`;
  document.getElementById("discover-prev").disabled = state.discoverPage <= 1;
  document.getElementById("discover-next").disabled = !state.discoverFull;
}

function showDiscoverMessage(message, actionLabel, action) {
  const list = document.getElementById("discover-list");
  list.innerHTML = "";
  const wrapper = document.createElement("div");
  wrapper.className = "discover-message";
  const text = document.createElement("span");
  text.className = "note";
  text.textContent = message;
  wrapper.appendChild(text);
  if (actionLabel && action) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "button";
    button.textContent = actionLabel;
    button.addEventListener("click", action);
    wrapper.appendChild(button);
  }
  list.appendChild(wrapper);
}

// The category list comes from what the page actually returned, so it never offers
// an empty filter.
function fillCategories(entries) {
  const select = document.getElementById("discover-category");
  const current = state.category || "";
  const categories = [...new Set(entries.map((entry) => entry.category).filter(Boolean))].sort();
  select.innerHTML = "";
  const all = document.createElement("option");
  all.value = "";
  all.textContent = "All categories";
  select.appendChild(all);
  for (const category of categories) {
    const option = document.createElement("option");
    option.value = category;
    option.textContent = category;
    select.appendChild(option);
  }
  select.value = categories.includes(current) ? current : "";
  state.category = select.value;
}

function visibleEntries() {
  return (state.discoverEntries || []).filter((entry) => {
    if (!state.showNsfw && entry.nsfw) return false;
    if (state.category && entry.category !== state.category) return false;
    return true;
  });
}

function renderDiscover() {
  const list = document.getElementById("discover-list");
  list.innerHTML = "";
  const entries = visibleEntries();
  if (!entries.length) {
    const query = document.getElementById("discover-query").value.trim();
    const hasHidden = (state.discoverEntries || []).length > 0;
    if (hasHidden) {
      const canClear = Boolean(state.category);
      showDiscoverMessage(
        "everything on this page is hidden by the filters",
        canClear ? "Clear category filter" : null,
        canClear
          ? () => {
              state.category = "";
              document.getElementById("discover-category").value = "";
              renderDiscover();
            }
          : null
      );
    } else if (state.discoverPage > 1) {
      showDiscoverMessage("nothing on this page", "Previous page", () => {
        state.discoverPage = Math.max(1, state.discoverPage - 1);
        loadDiscover();
      });
    } else {
      showDiscoverMessage(
        "nothing found",
        query ? "Clear search" : null,
        query
          ? () => {
              document.getElementById("discover-query").value = "";
              state.discoverPage = 1;
              loadDiscover();
            }
          : null
      );
    }
    return;
  }
  for (const entry of entries) {
    const card = document.createElement("article");
    card.className = "card";
    card.dataset.id = entry.id;
    const installed = state.mods.find((mod) => mod.submission === entry.id);
    card.innerHTML = `
      <div class="cover" data-cover="${entry.id}">
        ${entry.nsfw ? '<span class="badge warn" title="the catalogue marks this entry as having content ratings">18+</span>' : ""}
      </div>
      <h3>${escapeHtml(entry.name)}</h3>
      <p class="meta">${escapeHtml(entry.author)} · ${escapeHtml(entry.category)}</p>
      <p class="meta">${entry.downloads > 0 ? `${entry.downloads} downloads` : "downloads not hydrated"} · id ${entry.id}</p>
      <div class="card-actions">
        ${
          installed
            ? `<button class="button" data-update="${entry.id}">Update</button>`
            : `<button class="button primary" data-install="${entry.id}">Install</button>`
        }
      </div>`;
    list.appendChild(card);
    loadThumb(entry, card);
  }
}

// The page never loads a remote image: Rust downloads and caches it, then the
// custom protocol serves it from disk.
async function loadThumb(entry, card) {
  if (!entry.thumbnail) return;
  const cover = card.querySelector(".cover");
  if (!cover) return;
  const cached = state.thumbs[entry.id];
  if (cached) {
    cover.style.backgroundImage = `url("${cached}")`;
    return;
  }
  const response = await call("thumb", { url: entry.thumbnail });
  if (!response || !response.ok) return;
  // Accept both shapes: an object with `name`/`dataUrl`, or a bare name string.
  const data = response.data;
  const name = typeof data === "string" ? data : data && data.name;
  const dataUrl = data && data.dataUrl;
  const source = dataUrl || (name ? `/thumbs/${name}` : "");
  if (!source) return;
  state.thumbs[entry.id] = source;
  cover.style.backgroundImage = `url("${source}")`;
  cover.classList.add("loaded");
}

document.getElementById("discover-search").addEventListener("click", () => {
  state.discoverPage = 1;
  loadDiscover();
});
document.getElementById("discover-refresh").addEventListener("click", loadDiscover);
document.getElementById("discover-sort").addEventListener("change", () => {
  state.discoverPage = 1;
  loadDiscover();
});
document.getElementById("discover-category").addEventListener("change", (event) => {
  state.category = event.target.value;
  renderDiscover();
});
document.getElementById("discover-nsfw").addEventListener("change", (event) => {
  state.showNsfw = event.target.checked;
  call("settings_set", { nsfw: state.showNsfw });
  renderDiscover();
});
document.getElementById("discover-next").addEventListener("click", () => {
  state.discoverPage += 1;
  loadDiscover();
});
document.getElementById("discover-prev").addEventListener("click", () => {
  state.discoverPage = Math.max(1, state.discoverPage - 1);
  loadDiscover();
});

document.getElementById("discover-list").addEventListener("click", async (event) => {
  const updateButton = event.target.closest("[data-update]");
  const installButton = event.target.closest("[data-install]");
  const button = updateButton || installButton;
  if (!button) return;
  const updating = Boolean(updateButton);
  const id = Number(updating ? button.dataset.update : button.dataset.install);
  const card = button.closest(".card");
  const note = (text) => {
    let line = card.querySelector("[data-note]");
    if (!line) {
      line = document.createElement("p");
      line.className = "meta";
      line.dataset.note = "1";
      card.appendChild(line);
    }
    line.textContent = text;
  };

  // A submission with several files needs a choice. Picking the first one
  // silently is how a user ends up installing the wrong variant.
  const chosen = card.querySelector("select[data-file]");
  let fileId = chosen ? Number(chosen.value) : null;

  if (!chosen) {
    button.disabled = true;
    button.textContent = "checking files…";
    const files = await call("files", { id });
    if (!files || !files.ok) {
      button.disabled = false;
      button.textContent = "Install";
      note(`failed: ${files ? files.error : "no bridge"}`);
      return;
    }
    const list = files.data || [];
    card.__files = list;
    if (list.length > 1) {
      const select = document.createElement("select");
      select.dataset.file = "1";
      for (const file of list) {
        const option = document.createElement("option");
        option.value = file.id;
        option.textContent = `${file.name} (${formatBytes(file.size)})`;
        select.appendChild(option);
      }
      card.insertBefore(select, card.querySelector(".card-actions"));
      button.disabled = false;
      button.textContent = "Install selected";
      note(`${list.length} files available`);
      return;
    }
    if (list.length === 1) {
      fileId = list[0].id;
    }
  }

  button.disabled = true;
  button.textContent = updating ? "updating…" : "installing…";
  // A wait with a size attached feels shorter than a wait with nothing.
  const chosenFile = (card.__files || []).find((file) => file.id === fileId) || (card.__files || [])[0];
  const size = chosenFile && chosenFile.size > 0 ? formatBytes(chosenFile.size) : "";
  note(
    updating
      ? `downloading${size ? ` ${size}` : ""}, preparing the new version beside the old one…`
      : `downloading${size ? ` ${size}` : ""}, importing and preparing…`
  );
  const args = { id };
  if (fileId) args.fileId = fileId;
  const response = await call(updating ? "update" : "install", args);
  if (!response || !response.ok) {
    button.disabled = false;
    button.textContent = updating ? "Update" : "Install";
    note(`failed: ${response ? response.error : "no bridge"}`);
    return;
  }
  if (response.data && response.data.job) {
    // The job events drive the rest: progress, done, failure or cancellation.
    button.disabled = true;
    button.textContent = "queued…";
    note("queued…");
    return;
  }
  const data = response.data;
  button.textContent = updating ? "updated" : "installed";
  note(
    updating
      ? `${data.id} v${data.version} — ${data.targets} target(s); replaced ${(data.replaced_versions || []).join(", ") || "nothing"}`
      : `${data.id} v${data.version} — ${data.targets} target(s), enabled`
  );
  await load();
});

// ---------------------------------------------------------------------------
// Settings and detection
// ---------------------------------------------------------------------------
async function loadAddons() {
  const summary = document.getElementById("addons-summary");
  const list = document.getElementById("addons-list");
  summary.textContent = "Checking…";
  list.hidden = true;
  list.replaceChildren();

  const response = await call("addons");
  if (!response || !response.ok) {
    summary.textContent = "Could not check the game folder for add-ons.";
    return;
  }
  const data = response.data;
  if (!data.found || data.addons.length === 0) {
    summary.textContent = "No add-ons found in the game folder.";
    return;
  }

  summary.textContent = "Add-ons found in the game folder:";
  for (const addon of data.addons) {
    const row = document.createElement("li");
    const name = document.createElement("strong");
    name.textContent = addon.name;
    row.textContent = ` — ${addon.kind}: ${addon.markers.join(", ")}`;
    row.prepend(name);
    list.appendChild(row);
  }
  for (const note of data.notes) {
    const row = document.createElement("li");
    row.className = "meta";
    row.textContent = note;
    list.appendChild(row);
  }
  list.hidden = false;
}

const pauseScenery = document.getElementById("pause-scenery");
const sceneryStorageKey = "umml.scenery.paused";

function updateScenery() {
  document.documentElement.toggleAttribute("data-scenery-paused", pauseScenery.checked);
}

try {
  pauseScenery.checked = window.localStorage.getItem(sceneryStorageKey) === "1";
} catch {
  // Storage may be disabled. The checkbox still controls this window.
}
updateScenery();

pauseScenery.addEventListener("change", () => {
  updateScenery();
  try {
    window.localStorage.setItem(sceneryStorageKey, pauseScenery.checked ? "1" : "0");
  } catch {
    // Keep the current window's choice if persistence is unavailable.
  }
});

const themeSelect = document.getElementById("theme-select");
const systemTheme = window.matchMedia("(prefers-color-scheme: dark)");

function applyTheme(theme) {
  themeSelect.value = theme;
  document.documentElement.dataset.theme =
    theme === "system" ? (systemTheme.matches ? "dark" : "light") : theme;
}

systemTheme.addEventListener("change", () => {
  if (themeSelect.value === "system") applyTheme("system");
});

async function loadSettings() {
  const response = await call("settings_get");
  await loadAddons();
  if (!response || !response.ok) return;
  const settings = response.data || {};
  state.dat = settings.dat_path || "";
  if (settings.dat_path) document.getElementById("dat-path").value = settings.dat_path;
  if (settings.meta_path) document.getElementById("meta-path").value = settings.meta_path;
  if (settings.meta_key) document.getElementById("meta-key").value = settings.meta_key;
  if (settings.theme) applyTheme(settings.theme);
  // NSFW is off unless the user turned it on; the setting is the source of truth.
  state.showNsfw = Boolean(settings.nsfw);
  document.getElementById("discover-nsfw").checked = state.showNsfw;
  if (settings.manager) document.getElementById("manager-path").value = settings.manager;
}

themeSelect.addEventListener("change", (event) => {
  applyTheme(event.target.value);
  call("settings_set", { theme: event.target.value });
});

document.getElementById("play").addEventListener("click", async () => {
  const button = document.getElementById("play");
  button.disabled = true;
  const response = await call("launch", state.launchAnyway ? { anyway: true } : {});
  button.disabled = false;
  if (!response || !response.ok) {
    state.launchAnyway = false;
    resultText(`could not launch: ${response ? response.error : "no bridge"}`);
    return;
  }
  const data = response.data;
  // Drift blocks the launch once; the second press is the user's consent.
  if (data.blocked) {
    state.launchAnyway = true;
    const drifted = (data.preflight && data.preflight.drifted) || [];
    const first = drifted[0] || { state: "changed", path: "" };
    resultText(
      `launch blocked: ${drifted.length} active file(s) changed outside the manager (${first.state}: ${first.path}) — press Play again to launch anyway`
    );
    return;
  }
  state.launchAnyway = false;
  resultText(
    `launching via ${data.via}${data.app_id ? ` (app ${data.app_id})` : ""} — the game takes a moment`
  );
});

for (const [element, key] of [["dat-path", "dat_path"], ["meta-path", "meta_path"], ["meta-key", "meta_key"]]) {
  document.getElementById(element).addEventListener("change", async (event) => {
    const value = event.target.value.trim();
    const response = await call("settings_set", { [key]: value });
    if (!response || !response.ok) {
      resultText(`failed: ${response ? response.error : "no bridge"}`);
      return;
    }
    if (key === "dat_path") {
      state.dat = value;
      await loadAddons();
    }
    resultText("settings saved");
  });
}

async function detectGame() {
  const buttons = ["setup-detect", "detect"].map((name) => document.getElementById(name));
  buttons.forEach((button) => {
    button.disabled = true;
  });
  const response = await call("detect");
  buttons.forEach((button) => {
    button.disabled = false;
  });
  if (!response || !response.ok) {
    document.getElementById("detect-result").textContent = `failed: ${response ? response.error : "no bridge"}`;
    return;
  }
  const data = response.data;
  if (!data.found) {
    document.getElementById("detect-result").textContent = data.source;
    resultText("game not found; set the paths in Settings");
    return;
  }
  state.gameFound = true;
  state.dat = data.dat_path;
  document.getElementById("dat-path").value = data.dat_path;
  document.getElementById("meta-path").value = data.meta_path;
  document.getElementById("detect-result").textContent = data.source;
  document.getElementById("setup-banner").hidden = true;
  resultText(`game found: ${data.game}`);
  await load();
}

document.getElementById("setup-detect").addEventListener("click", detectGame);
document.getElementById("detect").addEventListener("click", detectGame);

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------
document.querySelectorAll(".tab").forEach((tab) => {
  tab.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach((item) => {
      item.classList.toggle("active", item === tab);
      if (item === tab) item.setAttribute("aria-current", "page");
      else item.removeAttribute("aria-current");
    });
    document.querySelectorAll(".view").forEach((view) => view.classList.remove("active"));
    document.getElementById(`view-${tab.dataset.view}`).classList.add("active");
    if (tab.dataset.view === "discover") loadDiscover();
  });
});

async function load() {
  if (!bridged()) {
    renderProfileIdentity();
    renderMods();
    if (state.mods.length) select(state.mods[0].id);
    else select(null);
    return;
  }
  await loadSettings();
  const response = await call("library_summary", { profile: state.profile });
  if (response && response.ok) {
    const data = response.data;
    state.mods = data.mods || [];
    state.profile = data.profile || "Default";
    const profileNames = Array.isArray(data.profiles) ? [...data.profiles] : [];
    if (!profileNames.includes("Default")) profileNames.unshift("Default");
    if (!profileNames.includes(state.profile)) profileNames.push(state.profile);
    state.profiles = profileNames;
    state.totalBytes = data.total_bytes || 0;
    state.cacheBytes = data.cache_bytes || 0;
    state.pending = data.pending || 0;
    state.activeTargets = data.active_targets || 0;
    state.gameFound = Boolean(data.game_found);
    state.manager = data.manager || "";
    if (state.manager) document.getElementById("manager-path").value = state.manager;

    profileSelect.innerHTML = "";
    for (const name of state.profiles) {
      const option = document.createElement("option");
      option.textContent = name;
      option.selected = name === state.profile;
      profileSelect.appendChild(option);
    }
    renderProfileIdentity();

    document.getElementById("game-pill").textContent = state.gameFound ? "game found" : "game not found";
    document.getElementById("setup-banner").hidden = state.gameFound;
    if (!state.gameFound) {
      document.getElementById("setup-text").textContent =
        "Set the game folder in Settings, or let the manager search your Steam libraries.";
      // A first run should not require a click the program can do itself.
      if (!detectAttempted) {
        detectAttempted = true;
        detectGame();
      }
    }
    if (state.selectedId && !state.mods.some((mod) => mod.id === state.selectedId)) {
      state.selectedId = null;
    }
    renderMods();
    if (!state.selectedId && state.mods.length) select(state.mods[0].id);
    else select(state.selectedId);
    refreshUpdates();
  } else {
    document.getElementById("game-pill").textContent = "bridge error";
    console.error("library_summary failed", response);
    renderMods();
  }
}

// The catalogue is asked in the background: a slow provider must not hold up the
// library, and a failure only means "no update badges today".
async function refreshUpdates() {
  const response = await call("updates");
  if (!response || !response.ok) return;
  state.updates = response.data || [];
  renderMods();
  if (state.selectedId) select(state.selectedId);
}

window.__ummlBoot = load;
load();

// The game can be started outside the manager; the pill should not lie for long.
async function refreshStatus() {
  const response = await call("status");
  if (!response || !response.ok) return;
  const running = Boolean(response.data.running);
  const pill = document.getElementById("game-pill");
  if (running) pill.textContent = "game running";
  else pill.textContent = state.gameFound ? "game found" : "game not found";

  const play = document.getElementById("play");
  play.disabled = running;
  document.getElementById("play-label").textContent = running ? "Game running" : "Play";
  play.title = running ? "Close the game before applying or restoring" : "Launch the game through Steam";
}

setInterval(refreshStatus, 5000);
setTimeout(refreshStatus, 1200);
// In a plain browser there is no bridge; still render the fallback so the page is
// not blank while a developer looks at it.
setTimeout(() => {
  if (!bridged()) load();
}, 300);
