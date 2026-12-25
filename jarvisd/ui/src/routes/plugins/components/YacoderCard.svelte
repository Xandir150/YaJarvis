<script>
  // Yacoder: одна кнопка даёт команду, которая ставит плагин в Claude Code и Codex на компьютере.
  import { onMount } from "svelte";
  import { api, copyText, icon, toast } from "#helpers/core.js";

  let info = $state.raw(null);
  let command = $state("");
  let busy = $state(false);
  // Установщик кладёт на компьютер скрипт удаления: колонка сама до компьютера не дотянется.
  const REMOVE = "sh ~/.yacoder/remove.sh";
  let disconnected = $state(false);

  onMount(async () => {
    info = await api("GET", "/api/coder").catch(() => null);
  });

  async function run(action) {
    busy = true;
    try {
      await action();
    } catch (error) {
      toast(error.message, true);
    } finally {
      busy = false;
    }
  }

  const copy = (text) => copyText(text).then(() => toast("Команда скопирована"), () => toast("Не получилось скопировать", true));
  const connect = () => run(async () => {
    const data = await api("POST", "/api/coder", {});
    command = data.command;
    disconnected = false;
    info = { connected: true, tail: data.tail };
    await copy(command);
  });
  const disconnect = () => run(async () => {
    if (!confirm("Отключить все кодеры от колонки?")) return;
    await api("DELETE", "/api/coder");
    command = "";
    disconnected = true;
    info = { connected: false, tail: "" };
  });
</script>

{#if info}
  <section class="sec yac-sec" data-yacoder>
    <div class="sec-b">
      <div class="yac-row">
        <span class="yac-ic" class:on={info.connected}>{@html icon("terminal")}</span>
        <span class="yac-t">
          <b>Yacoder</b>
          <small>Claude Code и Codex спрашивают вас голосом.</small>
          {#if info.connected || command}
            <small>Напишите агенту <span class="yac-say">«общаемся через Джарвиса»</span>.</small>
          {/if}
        </span>
        <div class="yac-actions">
          {#if command}
            <button type="button" class="btn" onclick={() => command = ""}>Скрыть</button>
          {:else}
            <button type="button" class="btn" disabled={busy} onclick={connect}>{info.connected ? "Ещё компьютер" : "Подключить"}</button>
            {#if info.connected}
              <button type="button" class="btn ghost danger" disabled={busy} onclick={disconnect}>Отключить</button>
            {/if}
          {/if}
        </div>
      </div>
      {#if command}
        <div class="yac-cmd">
          <span>Выполните в терминале на компьютере из той же сети (macOS или Linux):</span>
          <div class="yac-line">
            <code data-yacoder-command>{command}</code>
            <button type="button" class="btn" onclick={() => copy(command)}>Копировать</button>
          </div>
        </div>
      {:else if disconnected}
        <div class="yac-cmd">
          <span>Колонка отключена. Чтобы убрать плагин и с компьютера, выполните на нём:</span>
          <div class="yac-line">
            <code data-yacoder-remove>{REMOVE}</code>
            <button type="button" class="btn" onclick={() => copy(REMOVE)}>Копировать</button>
          </div>
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .yac-row {display:grid;grid-template-columns:36px minmax(0,1fr) auto;align-items:center;gap:14px}
  .yac-ic {display:grid;place-items:center;width:36px;height:36px;border-radius:10px;background:var(--raise);color:var(--fg2)}
  .yac-ic.on {color:#ff9044;background:rgb(255 144 68 / .13)}
  .yac-ic :global(.ic) {width:18px;height:18px}
  .yac-t {display:grid;gap:2px;min-width:0}
  .yac-t b {font-size:14px;font-weight:620}
  .yac-t small {font-size:12.5px;line-height:1.45;color:var(--fg2)}
  .yac-actions {display:flex;gap:8px;flex-wrap:wrap;justify-content:flex-end}
  .yac-row .btn {min-width:112px;justify-content:center}
  .yac-cmd {display:grid;gap:8px}
  .yac-cmd > span {font-size:12.5px;line-height:1.45;color:var(--fg2)}
  .yac-say {white-space:nowrap}
  .yac-line {display:flex;gap:8px;align-items:flex-start}
  .yac-line code {flex:1;min-width:0;padding:8px 10px;border:1px solid var(--line);border-radius:8px;background:var(--bg);font:12px/18px var(--mono);overflow-wrap:anywhere;user-select:all}
  .yac-line .btn {flex:none}
  @media (max-width:560px) {
    .yac-row {grid-template-columns:36px minmax(0,1fr)}
    .yac-actions {grid-column:2;justify-content:flex-start}
    .yac-line {flex-direction:column;align-items:flex-start}
    .yac-line code {flex:none;align-self:stretch}
  }
</style>
