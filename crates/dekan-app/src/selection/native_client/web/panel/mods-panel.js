const MOD_CATEGORIES = [
  [null, "All mods", "Overview", "*"],
  ["skin", "Skins", "Primary", "skins"],
  ["map", "Maps", "Primary", "maps"],
  ["font", "Fonts", "Primary", "fonts"],
  ["announcer", "Announcers", "Primary", "announcers"],
  ["ui", "Interface (UI)", "Add-ons", "ui"],
  ["voiceover", "Voiceover", "Add-ons", "voiceover"],
  ["loadingScreen", "Loading Screen", "Add-ons", "loading_screen"],
  ["vfx", "Effects (VFX)", "Add-ons", "vfx"],
  ["sfx", "Audio (SFX)", "Add-ons", "sfx"],
  ["other", "Others", "Add-ons", "others"],
];
function panelNode(tag, cls, text, parent) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined && text !== null) node.textContent = text;
  if (parent) parent.appendChild(node);
  return node;
}
function panelButton(parent, label, action, primary = false) {
  const node = panelNode("button", "dekan-pop-btn" + (primary ? " primary" : ""), translate(label), parent);
  node.type = "button";
  node.onclick = ev => { ev.stopPropagation(); action(); };
  return node;
}
function installedMods() {
  const mods = state.catalog && state.catalog.mods;
  return ["skin", "map", "font", "announcer", "others"].flatMap(slot =>
    (mods && Array.isArray(mods[slot]) ? mods[slot] : []).map(item => ({
      ...item, category: item.category || (slot === "others" ? "other" : slot), slot,
    })));
}
function showExplore(anchor) {
  state.popoverTab = "explore";
  requestExplore("", 1);
  renderNavPopover(anchor);
}
function renderModsPanel(body, anchor) {
  body.classList.add("dekan-library-body");
  const all = installedMods();
  const layout = panelNode("div", "dekan-library", null, body);
  const sidebar = panelNode("aside", "dekan-library-sidebar", null, layout);
  let group;
  for (const [category, label, heading] of MOD_CATEGORIES) {
    if (heading !== group) {
      panelNode("div", "dekan-library-group", translate(heading), sidebar);
      group = heading;
    }
    const button = panelNode("button", "dekan-category" + (state.modCategory === category ? " active" : ""), null, sidebar);
    button.type = "button";
    button.dataset.category = category || "all";
    panelNode("span", "", translate(label), button);
    panelNode("span", "dekan-category-count", String(category ? all.filter(m => m.category === category).length : all.length), button);
    button.onclick = ev => { ev.stopPropagation(); state.modCategory = category; renderNavPopover(anchor); };
  }
  const content = panelNode("section", "dekan-library-content", null, layout);
  const selected = MOD_CATEGORIES.find(([key]) => key === state.modCategory) || MOD_CATEGORIES[0];
  const toolbar = panelNode("div", "dekan-library-toolbar", null, content);
  const heading = panelNode("div", "dekan-library-heading", null, toolbar);
  panelNode("h3", "", translate(selected[1]), heading);
  panelNode("small", "", "custom_mods/" + selected[3], heading);
  const actions = panelNode("div", "dekan-library-actions", null, toolbar);
  panelButton(actions, "Get mods", () => showExplore(anchor), true);
  panelButton(actions, "Folder", () => state.queue.push({ type: "open_mods_folder", category: state.modCategory }));
  const search = panelNode("input", "dekan-panel-search", null, content);
  search.id = "dekan-installed-search";
  search.type = "search";
  search.placeholder = translate("Search installed mods...");
  search.setAttribute("aria-label", search.placeholder);
  search.value = state.modQuery;
  const list = panelNode("div", "dekan-mod-results", null, content);
  function renderList() {
    list.replaceChildren();
    const query = norm(state.modQuery);
    const items = all.filter(m => (!state.modCategory || m.category === state.modCategory) && (!query || norm(m.name).includes(query)));
    const selection = cloneModSel();
    for (const item of items) {
      const active = item.slot === "others" ? selection.others.includes(item.id) : selection[item.slot] === item.id;
      const row = panelNode("button", "dekan-chip dekan-mod-row" + (active ? " active" : ""), null, list);
      row.type = "button";
      row.setAttribute("aria-pressed", String(active));
      panelNode("strong", "dekan-mod-name", item.name, row);
      const category = MOD_CATEGORIES.find(([key]) => key === item.category);
      panelNode("small", "", translate(category ? category[1] : "Others"), row);
      row.onclick = ev => { ev.stopPropagation(); toggleModSlot(item.slot, item.id, anchor); };
    }
    if (items.length) return;
    const empty = panelNode("div", "dekan-mod-empty", null, list);
    const logo = panelNode("img", "dekan-empty-logo", null, empty);
    logo.src = DEKAN_ICON_URI;
    logo.alt = "Dekan";
    panelNode("h3", "", state.modQuery ? translate("No matching mods") : translate("No mods in {category}").replace("{category}", translate(selected[1])), empty);
    panelNode("p", "", translate("Download mods in Explore (RuneForge / Celestial) or add files to custom_mods/."), empty);
    const buttons = panelNode("div", "dekan-library-actions", null, empty);
    panelButton(buttons, "Explore RuneForge", () => showExplore(anchor), true);
    panelButton(buttons, "Open folder", () => state.queue.push({ type: "open_mods_folder", category: state.modCategory }));
  }
  search.oninput = () => { state.modQuery = search.value; renderList(); };
  renderList();
}
