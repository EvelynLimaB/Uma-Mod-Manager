// Prototype wiring for the UI contract. Mock data only: this file must not be
// mistaken for the application. When the Tauri shell lands, these functions call
// the Rust commands instead of returning literals.

const mods = [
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
    note: "Imported but not prepared yet. Preparing happens automatically after import in the full build.",
  },
};

const rows = document.getElementById("mod-rows");
const profilePill = document.getElementById("profile-pill");

function renderMods() {
  rows.innerHTML = "";
  for (const mod of mods) {
    const row = document.createElement("tr");
    row.dataset.id = mod.id;
    row.innerHTML = `
      <td>${mod.name}</td>
      <td>${mod.order}</td>
      <td>${mod.version}</td>
      <td>${mod.source}</td>
      <td class="state">${mod.state}</td>`;
    row.addEventListener("click", () => select(mod.id));
    rows.appendChild(row);
  }
}

function select(id) {
  for (const row of rows.querySelectorAll("tr")) {
    row.classList.toggle("selected", row.dataset.id === id);
  }
  const detail = details[id];
  if (!detail) return;
  document.getElementById("detail-title").textContent = detail.title;
  document.getElementById("detail-meta").textContent = detail.meta;
  document.getElementById("detail-note").textContent = detail.note;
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
});

document.getElementById("remove").addEventListener("click", () => {
  document.getElementById("conflict-note").textContent =
    "Removing a mod rewrites the registry. The files stay in the library, which is why the action is called Remove and not Delete.";
});

renderMods();
select(mods[0].id);
