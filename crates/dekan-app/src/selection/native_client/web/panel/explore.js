function requestExplore(query, page) {
  state.exploreQuery = query;
  state.queue.push({ type: "search_explore", query, page, category: null, sort: "trending", champion_id: null });
}
function renderExplorePanel(body, anchor) {
  const toolbar = panelNode("div", "dekan-library-toolbar", null, body);
  panelNode("h3", "", translate("Explore mods"), toolbar);
  panelButton(toolbar, "Import from Celestial", () => state.queue.push({ type: "import_celestial" }));
  const form = panelNode("form", "dekan-explore-search", null, body);
  const search = panelNode("input", "dekan-panel-search", null, form);
  search.id = "dekan-explore-search";
  search.type = "search";
  search.placeholder = translate("Search RuneForge...");
  search.setAttribute("aria-label", search.placeholder);
  search.value = state.exploreQuery;
  search.oninput = () => { state.exploreQuery = search.value; };
  const submit = panelNode("button", "dekan-pop-btn primary", translate("Search"), form);
  submit.type = "submit";
  form.onsubmit = ev => { ev.preventDefault(); requestExplore(search.value, 1); };
  const view = (state.catalog && state.catalog.explore) || {};
  if (view.loading) panelNode("p", "dekan-pop-empty", translate("Loading mods..."), body);
  if (view.error) panelNode("p", "dekan-pop-empty", translate("Could not load mods. Try again."), body);
  if (view.watch_status) panelNode("p", "dekan-pop-empty", translate("Import status") + ": " + exploreStatus(view.watch_status), body);
  const results = panelNode("div", "dekan-explore-results", null, body);
  for (const item of view.items || []) {
    const card = panelNode("article", "dekan-explore-card", null, results);
    const image = panelNode("img", "dekan-explore-thumbnail", null, card);
    image.alt = item.name;
    image.loading = "lazy";
    image.src = /^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/=]+$/.test(item.thumbnail || "") ? item.thumbnail : DEKAN_ICON_URI;
    image.onerror = () => { image.onerror = null; image.src = DEKAN_ICON_URI; image.classList.add("dekan-thumbnail-fallback"); };
    if (image.src === DEKAN_ICON_URI) image.classList.add("dekan-thumbnail-fallback");
    panelNode("strong", "", item.name, card);
    panelNode("small", "", item.author, card);
    panelButton(card, "Get mod", () => {
      const category = { skins: "skin", maps: "map", fonts: "font", announcers: "announcer", loading_screen: "loadingScreen", others: "other" }[item.category] || item.category || "other";
      state.queue.push({ type: "watch_mod_download", url: "https://runeforge.dev/mods/" + encodeURIComponent(item.slug), category, champion_id: item.champion_id || null, label: item.name });
    }, true);
  }
  if (!view.loading && !view.error && !(view.items || []).length) panelNode("p", "dekan-pop-empty", translate("No mods found. Search RuneForge or import your Celestial library."), results);
  const pagination = panelNode("div", "dekan-library-actions", null, body);
  const page = view.page || 1;
  if (page > 1) panelButton(pagination, "Previous", () => { requestExplore(state.exploreQuery, page - 1); renderNavPopover(anchor); });
  if ((view.items || []).length && page * 12 < (view.total || 0)) panelButton(pagination, "Next", () => { requestExplore(state.exploreQuery, page + 1); renderNavPopover(anchor); });
}
function exploreStatus(value) {
  const [status, detail] = String(value).split(/:(.*)/s);
  const labels = { watching: "Waiting for download", celestial_ok: "Imported mods", celestial_dup: "Already imported", celestial_none: "No Celestial mods found" };
  return translate(labels[status] || "Import status") + (detail ? " — " + detail : "");
}
