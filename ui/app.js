// UI wiring. In the native window these calls reach the Rust core; in a plain
// browser there is no bridge, so the mock data below is used for the prototype.

const fallbackMods = [
  { id: "gamebanana-638345", name: "dad rudolf glasses on", order: 1, version: "1576962", source: "gamebanana", state: "ready" },
  { id: "local-01", name: "Alternative home background", order: 2, version: "1.0.0", source: "local", state: "needs prepare" },
];

const details = {
  "gamebanana-638345": {
    title: "dad rudolf glasses on",
    meta: "gamebanana · 1576962 · umml-assets · global",
    note: "4 source bundles → 4 game targets. Prepared against the current metadata. No option groups, so the default selection applies.",
  },
  "local-01": {
    title: "Alternative home background",
    meta: "local · 1.0.0 · umml-assets · global",
    note: "Imported but not prepared yet.",
  },
};

let mods = fallbackMods;
const pending = new Map();
let nextId = 1;

function bridged() {
  return Boolean(window.ipc && window.ipc.postMessage);
}

function setBridgePill(state) {
  const pill = document.getElementById("game-pill");
  if (pill) pill.textContent = state;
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

const rows = document.getElementById("mod-rows");
const profilePill = document.getElementById("profile-pill");

function renderMods() {
  rows.innerHTML = "";
  mods.forEach((mod, index) => {
    const row = document.createElement("tr");
    row.dataset.id = mod.id;
    row.innerHTML = `
      <td>${mod.name}</td>
      <td>${index + 1}</td>
      <td>${mod.version}</td>
      <td>${mod.source}</td>
      <td class="state">${mod.state}</td>`;
    row.addEventListener("click", () => select(mod.id));
    rows.appendChild(row);
  });
}

function select(id) {
  for (const row of rows.querySelectorAll("tr")) {
    row.classList.toggle("selected", row.dataset.id === id);
  }
  const detail = details[id];
  document.getElementById("detail-title").textContent = detail ? detail.title : id;
  document.getElementById("detail-meta").textContent = detail ? detail.meta : "";
  document.getElementById("detail-note").textContent = detail ? detail.note : "";
}

document.querySelectorAll(".tab").forEach((tab) => {
  tab.addEventListener("click", () => {
    document.querySelectorAll(".tab").forEach((item) => item.classList.remove("active"));
    document.querySelectorAll(".view").forEach((view) => view.classList.remove("active"));
    tab.classList.add("active");
    document.getElementById(`view-${tab.dataset.view}`).classList.add("active");
  });
});

document.getElementById("profile-select").addEventListener("change", (event) => {
  profilePill.textContent = `Profile: ${event.target.value}`;
});

document.getElementById("theme-select").addEventListener("change", (event) => {
  document.documentElement.dataset.theme = event.target.value;
  call("settings_set", { theme: event.target.value });
});

document.getElementById("remove").addEventListener("click", () => {
  document.getElementById("conflict-note").textContent =
    "Removing a mod rewrites the registry. The files stay in the library, which is why the action is called Remove and not Delete.";
});

async function load() {
  if (!bridged()) {
    setBridgePill("bridge: no ipc");
    renderMods();
    select(mods[0].id);
    return;
  }
  const response = await call("library_summary");
  if (response && response.ok) {
    setBridgePill("bridge: live");
    const data = response.data;
    mods = data.mods.map((mod) => ({ ...mod }));
    const select = document.getElementById("profile-select");
    select.innerHTML = "";
    for (const name of data.profiles) {
      const option = document.createElement("option");
      option.textContent = name;
      select.appendChild(option);
    }
  } else {
    setBridgePill("bridge: error");
    console.error("library_summary failed", response);
  }
  renderMods();
  if (mods.length) select(mods[0].id);
}

window.__ummlBoot = load;
setTimeout(() => {
  if (mods === fallbackMods) load();
}, 600);
