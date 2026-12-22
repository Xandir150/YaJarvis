<script>
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { api, icon, toast } from "#helpers/core.js";
  import { favoriteChoices } from "#helpers/favorites.js";
  import { S, reload, speaker } from "#state/panelState.js";

  let snapshot = $derived($speaker || S || {});
  let ids = $derived(snapshot.settings?.home_favorites || []);
  let configured = $derived(Boolean(snapshot.home_assistant?.configured));
  let choices = $state.raw([]);
  let shown = $derived(ids.map((id) => choices.find((c) => c.id === id)).filter(Boolean));
  let busy = $state("");
  let saving = $state(false);
  let dialog = $state();
  const picked = new SvelteSet();
  let groups = $derived([...new Set(choices.map((c) => c.group))]);
  let failed = false;
  let loadedAt = 0;

  async function load() {
    loadedAt = Date.now();
    failed = false;
    const get = (url) => api("GET", url).catch(() => { failed = true; return {}; });
    const [panel, home] = await Promise.all([configured ? get("/api/home-assistant/panel") : {}, get("/api/home")]);
    choices = favoriteChoices(panel.entities || [], home.scenarios || [], home.devices || []);
  }

  onMount(() => { void load(); });

  /** Колонка или Home Assistant не ответили — пробуем ещё, но не на каждом опросе. */
  export function refresh() {
    if (failed && Date.now() - loadedAt > 10_000) void load();
  }

  async function run(choice) {
    busy = choice.id;
    try {
      if (choice.id.startsWith("home:")) await api("POST", `/api/home/scenarios/${encodeURIComponent(choice.id.slice(5))}/run`);
      else await api("POST", "/api/home-assistant/control", { entity_id: choice.id, action: "turn_on" });
      toast(`«${choice.name}» запущен`);
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = "";
    }
  }

  function edit() {
    picked.clear();
    for (const id of ids) picked.add(id);
    dialog.showModal();
    void load();
  }

  async function save() {
    saving = true;
    try {
      // Порядок кнопок — как отмечали.
      // Удалённые сцены выкидываем, но только если список пришёл целиком.
      const known = [...picked].filter((id) => failed || choices.some((c) => c.id === id));
      await api("PUT", "/api/settings", { home_favorites: known });
      await reload();
      dialog.close();
    } catch (error) {
      toast(error.message, true);
    } finally {
      saving = false;
    }
  }
</script>

{#if choices.length}
  <div class="home-fav" role="group" aria-label="Любимые сцены">
    {#each shown as choice (choice.id)}
      <button type="button" class="btn sm" disabled={busy === choice.id} onclick={() => run(choice)}>{choice.name}</button>
    {/each}
    <button type="button" class="btn ghost sm" aria-label="Выбрать сцены для главной" onclick={edit}>
      {#if shown.length}{@html icon("tune")}{:else}+ Сцены на главную{/if}
    </button>
  </div>
{/if}

<dialog bind:this={dialog} aria-labelledby="fav-title" closedby="any">
  <header>
    <h2 id="fav-title">Сцены на главной</h2>
    <button type="button" class="btn ghost sm" aria-label="Закрыть" onclick={() => dialog.close()}>{@html icon("x")}</button>
  </header>
  {#each groups as group (group)}
    <h3>{group}</h3>
    {#each choices.filter((c) => c.group === group) as c (c.id)}
      <label>
        <input type="checkbox" checked={picked.has(c.id)} disabled={!picked.has(c.id) && picked.size >= 12}
          onchange={(event) => event.currentTarget.checked ? picked.add(c.id) : picked.delete(c.id)}>
        <span>{c.name}</span>
      </label>
    {/each}
  {/each}
  <footer>
    <button type="button" class="btn primary sm" disabled={saving} onclick={save}>{saving ? "Сохраняю…" : "Готово"}</button>
  </footer>
</dialog>

<style>
  .home-fav { grid-area: fav; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .home-fav button { flex: none; }
  /* На телефоне — одной прокручиваемой строкой. */
  @media (max-width: 860px) {
    .home-fav { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: none; min-width: 0; }
  }
  .home-fav :global(.ic) { width: 15px; height: 15px; }
  dialog { position: fixed; inset: 0; margin: auto; width: min(380px, calc(100vw - 24px)); max-height: calc(100dvh - 24px); overflow: auto;
    padding: 18px 20px; color: var(--fg); background: var(--card); border: 1px solid #ffffff1a; border-radius: 20px; box-shadow: 0 20px 85px #0008; }
  dialog::backdrop { background: #08080d99; backdrop-filter: blur(8px); }
  header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  header :global(.ic) { width: 15px; height: 15px; }
  h2 { margin: 0; font-size: 17px; }
  h3 { margin: 14px 0 4px; font-size: 12px; font-weight: 600; color: var(--fg3); }
  label { display: flex; align-items: center; gap: 10px; min-height: 36px; font-size: 14px; cursor: pointer; }
  footer { display: flex; justify-content: flex-end; margin-top: 14px; }
</style>
