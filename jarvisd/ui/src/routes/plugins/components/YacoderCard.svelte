<script>
  // Yacoder: одна кнопка даёт команду, которая ставит плагин в Claude Code и Codex на компьютере.
  import { onMount } from "svelte";
  import { api, copyText, toast } from "#helpers/core.js";

  let info = $state.raw(null);
  let command = $state("");
  let busy = $state(false);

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

  const copy = () => copyText(command).then(() => toast("Команда скопирована"), () => toast("Не получилось скопировать", true));
  const connect = () => run(async () => {
    const data = await api("POST", "/api/coder", {});
    command = data.command;
    info = { connected: true, tail: data.tail };
    await copy();
  });
  const disconnect = () => run(async () => {
    if (!confirm("Отключить все кодеры от колонки?")) return;
    await api("DELETE", "/api/coder");
    command = "";
    info = { connected: false, tail: "" };
  });
</script>

{#if info}
  <div class="card" data-yacoder>
    <h3>Yacoder: голос для Claude Code и Codex</h3>
    <p class="note">Напишите агенту «общаемся через Джарвиса», и он будет спрашивать голосом и слушать ответ. Колонка и компьютер должны быть в одной сети.</p>
    {#if command}
      <div class="f">
        <label for="yacoder-command">Выполните эту команду в терминале на компьютере (macOS или Linux)</label>
        <input id="yacoder-command" class="code" readonly value={command} onfocus={(event) => event.currentTarget.select()}>
      </div>
    {/if}
    <div class="row">
      {#if command}
        <button type="button" class="btn" onclick={copy}>Скопировать команду</button>
      {:else}
        <button type="button" class="btn" disabled={busy} onclick={connect}>{info.connected ? "Подключить ещё компьютер" : "Подключить"}</button>
      {/if}
      {#if info.connected}
        <button type="button" class="btn ghost danger" disabled={busy} onclick={disconnect}>Отключить</button>
      {/if}
    </div>
  </div>
{/if}
