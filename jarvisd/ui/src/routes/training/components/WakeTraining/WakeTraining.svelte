<script module>
  const defaultPhrase = "Джарвис";
  const positives = 10;
  const negatives = 3;
  const totalSamples = positives + negatives;
  const STEPS = [
    ["check", "Проверка"],
    ["phrase", "Фраза"],
    ["record", "Запись"],
    ["train", "Обучение"],
    ["done", "Готово"],
  ];
  const positiveTips = [
    "Обычным голосом, как зовёте колонку",
    "Чуть тише, будто рядом ночью",
    "Громче, как из другой комнаты",
    "Встаньте подальше, через комнату",
    "Побыстрее",
    "Помедленнее, чётко",
    "С вопросительной интонацией",
    "Как команду, коротко",
    "Ещё раз обычным голосом",
    "Ещё раз с привычного расстояния",
  ];
  const negativeTips = [
    "Любая обычная фраза, например «включи свет на кухне»",
    "Другая фраза без слова активации, например «какая сегодня погода»",
    "Что-то похожее по звучанию, но не само слово",
  ];
  const BASE_CHECKS = 3;

  function sampleLabel(index, word) {
    return index < positives ? `«${word}» ${index + 1}` : `Фон ${index - positives + 1}`;
  }

  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
</script>

<script>
  import { onMount } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { api, toast, upload } from "#helpers/core.js";
  import { profileWakeWords, reload, S } from "#state/panelState.js";
  import { PL, plCatalog, plEnable, plInstall, plInstalled, plLoad, plOfficial } from "#state/plugins.js";
  import { PROFILES, loadWakeProfiles, modelLabel, recordWakeSample, selectWakeProfile, wakeSampleUrl } from "#helpers/wake-training.js";
  import styles from "./WakeTraining.module.css";

  const controller = new AbortController();
  const { signal } = controller;
  const results = new SvelteMap();

  let step = $state("check");
  let data = $state.raw(null);
  let loadError = $state("");
  let busy = $state("");
  let checking = $state(true);
  let plugin = $state.raw(null);
  let inCatalog = $state(false);
  let catalogError = $state("");
  let mic = $state(false);
  let baseModel = $state(false);
  let mode = $state("new");
  let improveId = $state("");
  let phrase = $state("");
  let phraseInput = $state();
  let samples = $state.raw([]);
  let selected = $state(0);
  let prompt = $state("");
  let previewUrl = $state("");
  let audio = $state();
  let trained = $state.raw(null);
  let testResult = $state("");
  let active = $state(false);
  let badSample = $state(null);

  let pluginReady = $derived(Boolean(plugin?.enabled && plugin?.running));
  let ready = $derived(pluginReady && mic);
  let complete = $derived(samples.filter(Boolean).length === totalSamples);
  let next = $derived(samples.length);
  let positiveCount = $derived(Math.min(samples.length, positives));
  let negativeCount = $derived(Math.max(0, samples.length - positives));
  let stepIndex = $derived(STEPS.findIndex(([id]) => id === step));
  let canAdvanceFromPhrase = $derived(phrase.trim().length > 0);
  let ownerOf = $derived((profile) => (S?.profiles || []).find((p) => profileWakeWords(p).includes("profile:" + profile.id)));

  onMount(() => {
    void check();
    return () => {
      controller.abort();
      clearPreview();
    };
  });

  async function check() {
    checking = true;
    try {
      await Promise.all([plLoad(), plCatalog(false, "official"), reload(signal).catch(() => {})]);
      if (signal.aborted) return;
      plugin = plInstalled("training") || null;
      inCatalog = Boolean(plOfficial("training"));
      catalogError = PL.official.error || "";
      mic = Boolean(S.speaker?.mic);
      baseModel = Boolean(S.speaker?.wake_model);
      if (pluginReady) await refresh();
    } finally {
      if (!signal.aborted) checking = false;
    }
  }

  // После установки или включения плагин стартует не сразу — ждём до 15 секунд.
  async function settle() {
    for (let i = 0; i < 10 && !signal.aborted; i++) {
      await check();
      if (pluginReady) return;
      await wait(1500);
    }
  }

  async function refresh() {
    try {
      data = await loadWakeProfiles(signal);
      loadError = "";
    } catch (error) {
      if (!signal.aborted) loadError = error.message;
    }
  }

  async function run(operation, action) {
    if (busy) return;
    busy = operation;
    try {
      await action();
    } catch (error) {
      if (signal.aborted) return;
      const match = operation === "train" && /(?:«Фраза |В записи )(\d+)/iu.exec(error.message);
      if (match && +match[1] >= 1 && +match[1] <= positives) {
        badSample = +match[1] - 1;
        step = "record";
        listen(badSample);
      } else {
        toast(error.message, true);
      }
    } finally {
      busy = "";
    }
  }

  function installPlugin() {
    void run("install", async () => {
      await plInstall(undefined, "training");
      await settle();
    });
  }

  function enablePlugin() {
    void run("enable", async () => {
      await plEnable("training", true);
      await settle();
    });
  }

  function chooseMode(value) {
    mode = value;
    if (value === "new") {
      phrase = "";
    } else if (value === "ready") {
      phrase = defaultPhrase;
    } else {
      pickImprove(improveId || data?.selected || "");
    }
  }

  function pickImprove(id) {
    improveId = id;
    const profile = data?.profiles.find((p) => p.id === id) || data?.profiles[0];
    if (profile) {
      improveId = profile.id;
      phrase = profile.phrase;
    }
  }

  function goPhrase() {
    if (mode === "improve" && !phrase) pickImprove(data?.selected || "");
    step = "phrase";
  }

  function goRecord() {
    if (!phrase.trim()) {
      toast("Введите слово или фразу", true);
      phraseInput?.focus();
      return;
    }
    step = "record";
  }

  function clearPreview() {
    audio?.pause();
    if (previewUrl) URL.revokeObjectURL(previewUrl);
    previewUrl = "";
  }

  function listen(index) {
    clearPreview();
    selected = index;
    if (samples[index]) previewUrl = wakeSampleUrl(samples[index]);
  }

  function record(index) {
    const word = phrase.trim();
    void run("record", async () => {
      clearPreview();
      prompt = "Приготовьтесь…";
      try {
        const pcm = await recordWakeSample(signal, 700, () => {
          prompt = index < positives ? `Говорите «${word}»` : `Говорите любую фразу, но не «${word}»`;
        });
        signal.throwIfAborted();
        const list = samples.slice();
        list[index] = pcm;
        samples = list;
        if (index === badSample) badSample = null;
      } finally {
        if (!signal.aborted) {
          prompt = "";
          listen(Math.min(index, samples.length - 1));
        }
      }
    });
  }

  function train() {
    if (!complete) return;
    const url = "/api/train/wake/train?phrase=" + encodeURIComponent(phrase.trim());
    void run("train", async () => {
      audio?.pause();
      const result = await upload("POST", url, new Blob(samples));
      if (signal.aborted) return;
      trained = result.profile || null;
      testResult = "";
      active = false;
      clearPreview();
      await refresh();
      step = "done";
    });
  }

  function testTrained() {
    if (!trained) return;
    void run("test", async () => {
      audio?.pause();
      testResult = "Приготовьтесь…";
      try {
        const pcm = await recordWakeSample(signal, 800, () => { testResult = `Говорите «${trained.phrase}»`; });
        const result = await upload("POST", "/api/train/wake/test/" + encodeURIComponent(trained.id), pcm, { signal });
        testResult = result.detected ? `«${trained.phrase}» распознана. Модель работает.` : "Не распознана. Попробуйте ещё раз, а если снова нет — улучшите фразу.";
      } catch (error) {
        if (!signal.aborted) testResult = error.message;
      }
    });
  }

  function activate() {
    if (!trained) return;
    void run("select", async () => {
      await selectWakeProfile(trained.id);
      if (signal.aborted) return;
      data = { ...data, selected: trained.id };
      active = true;
      await reload();
      toast(`«${trained.phrase}» включена`);
    });
  }

  function restart(nextMode) {
    clearPreview();
    const base = trained;
    samples = [];
    selected = 0;
    testResult = "";
    mode = nextMode;
    if (nextMode === "improve" && base) {
      improveId = base.id;
      phrase = base.phrase;
    } else {
      improveId = "";
      phrase = "";
    }
    trained = null;
    badSample = null;
    step = "phrase";
  }

  function changeProfile(event) {
    const select = event.currentTarget;
    const id = select.value;
    select.value = data.selected;
    void run("select", async () => {
      await selectWakeProfile(id);
      results.clear();
      if (signal.aborted) return;
      data = { ...data, selected: id };
      await reload();
    });
  }

  function removeProfile(profile, owner) {
    const steps = [];
    if (profile.id === data.selected) steps.push("Выберите другую активную фразу.");
    if (owner) steps.push("Уберите её в разделе «Слова активации» у ассистента «" + owner.name + "» и сохраните профиль.");
    if (steps.length) {
      results.set(profile.id, "Пока нельзя удалить фразу. " + steps.join(" "));
      return;
    }
    if (!confirm(`Удалить модель «${profile.phrase}»?`)) return;
    void run("remove", async () => {
      await api("DELETE", PROFILES + "/" + encodeURIComponent(profile.id));
      if (signal.aborted) return;
      results.delete(profile.id);
      await refresh();
    });
  }

  function testProfile(profile) {
    void run("test", async () => {
      audio?.pause();
      results.set(profile.id, "Приготовьтесь…");
      try {
        const pcm = await recordWakeSample(signal, 800, () => results.set(profile.id, `Говорите «${profile.phrase}»`));
        const result = await upload("POST", "/api/train/wake/test/" + encodeURIComponent(profile.id), pcm, { signal });
        results.set(profile.id, result.detected ? `«${profile.phrase}» распознана` : `«${profile.phrase}» не распознана`);
      } catch (error) {
        if (!signal.aborted) results.set(profile.id, error.message);
      }
    });
  }

  function uploadModel(event) {
    const input = event.currentTarget;
    const file = input.files[0];
    input.value = "";
    if (!file) return;
    const modelUrl = PROFILES + "?phrase=" + encodeURIComponent(phrase.trim() || defaultPhrase);
    void run("upload", async () => {
      const result = await upload("PUT", modelUrl, file);
      if (signal.aborted) return;
      trained = result.profile || null;
      await refresh();
      step = "done";
    });
  }
</script>

<section class={styles.wizard} aria-labelledby="wizard-title">
  <h2 id="wizard-title" class={styles.title}>Мастер обучения фразы</h2>
  <ol class={styles.steps} aria-label="Шаги">
    {#each STEPS as [id, label], index (id)}
      <li class={[styles.stepItem, index < stepIndex && styles.past, index === stepIndex && styles.current]}
        aria-current={index === stepIndex ? "step" : undefined}>
        <span class={styles.num} aria-hidden="true">{index < stepIndex ? "✓" : index + 1}</span>
        <span class={styles.stepLabel}>{label}</span>
      </li>
    {/each}
  </ol>

  {#if step === "check"}
    <div class={styles.panel}>
      <h3>Проверка готовности</h3>
      <p class="note">Обучение идёт прямо на колонке и нуждается в плагине «Обучение слова» и работающем микрофоне.</p>
      <ul class={styles.checks}>
        <li class={styles.check}>
          <span class={[styles.badge, plugin ? styles.ok : styles.bad]}>{plugin ? "Скачан" : "Не скачан"}</span>
          <span class={styles.checkText}>Плагин «Обучение слова»{#if plugin}{" "}<small class="muted">v{plugin.version}</small>{/if}</span>
          {#if !plugin && !checking}
            <button class="btn sm primary" type="button" disabled={!!busy || !inCatalog} onclick={installPlugin}>
              {busy === "install" ? "Скачиваю…" : "Скачать"}
            </button>
          {/if}
        </li>
        {#if !plugin && !checking && (!inCatalog || catalogError)}
          <li class={styles.hint}>{catalogError || "Плагина нет в каталоге."} Нужен интернет на колонке: можно скачать вручную в <a href="/connections/training">подключениях</a>.</li>
        {/if}
        <li class={styles.check}>
          <span class={[styles.badge, !plugin ? styles.idle : pluginReady ? styles.ok : styles.bad]}>
            {!plugin ? "Ждёт скачивания" : pluginReady ? "Включён" : plugin.enabled ? "Запускается" : "Выключен"}
          </span>
          <span class={styles.checkText}>{!plugin ? "Плагин включён" : pluginReady ? "Плагин работает" : plugin.enabled ? "Плагин запускается, подождите" : "Плагин выключен, включите его"}{#if plugin?.error} <small class="muted">({plugin.error})</small>{/if}</span>
          {#if plugin && !plugin.enabled}
            <button class="btn sm primary" type="button" disabled={!!busy} onclick={enablePlugin}>
              {busy === "enable" ? "Включаю…" : "Включить"}
            </button>
          {:else if plugin && !pluginReady}
            <button class="btn sm" type="button" disabled={checking} onclick={settle}>Проверить ещё раз</button>
          {/if}
        </li>
        <li class={styles.check}>
          <span class={[styles.badge, mic ? styles.ok : styles.bad]}>{mic ? "Работает" : "Нет звука"}</span>
          <span class={styles.checkText}>Микрофон колонки{#if !mic && S.speaker?.mic_why} <small class="muted">({S.speaker.mic_why})</small>{/if}</span>
        </li>
        <li class={styles.check}>
          <span class={[styles.badge, baseModel ? styles.ok : styles.idle]}>{baseModel ? "Загружена" : "Не загружена"}</span>
          <span class={styles.checkText}>Базовая модель распознавания</span>
        </li>
        {#if !baseModel && !checking}
          <li class={styles.hint}>Базовая модель подгружается, когда «Джарвис» выбран в настройках хотя бы одного <a href="/profiles">ассистента</a>. Если обучение не пойдёт, включите его там.</li>
        {/if}
      </ul>
      <div class="row">
        <button class="btn" type="button" disabled={checking || !!busy} onclick={check}>{checking ? "Проверяю…" : "Проверить заново"}</button>
        <button class="btn primary" type="button" disabled={!ready || !!busy} onclick={goPhrase}>Далее</button>
        {#if !ready && !checking}<span class="note">{!pluginReady ? "Сначала скачайте и включите плагин." : "Нет звука с микрофона колонки."}</span>{/if}
      </div>
    </div>
  {:else if step === "phrase"}
    <div class={styles.panel}>
      <h3>Какую фразу учим</h3>
      <div class={styles.modes} role="radiogroup" aria-label="Что делаем">
        <button type="button" role="radio" aria-checked={mode === "new"} class={[styles.mode, mode === "new" && styles.modeOn]}
          onclick={() => chooseMode("new")}>
          <b>Новая фраза</b>
          <span>Своё имя или слово для колонки</span>
        </button>
        <button type="button" role="radio" aria-checked={mode === "improve"} class={[styles.mode, mode === "improve" && styles.modeOn]}
          disabled={!data} onclick={() => chooseMode("improve")}>
          <b>Улучшить сохранённую</b>
          <span>Если слышит плохо или часто ошибается</span>
        </button>
        <button type="button" role="radio" aria-checked={mode === "ready"} class={[styles.mode, mode === "ready" && styles.modeOn]}
          onclick={() => chooseMode("ready")}>
          <b>Готовая модель</b>
          <span>Дообучили на компьютере? Загрузите wake_new.bin</span>
        </button>
      </div>
      {#if mode === "ready"}
        <div class="f">
          <label for="wake-phrase">Для какой фразы эта модель</label>
          <input id="wake-phrase" type="text" maxlength="48" autocomplete="off" bind:value={phrase}>
          <p class="note">Для файла из архива «Дообучить на компьютере» оставьте «Джарвис».</p>
        </div>
        <div class="f">
          <label for="wake-model">Файл модели (.bin)</label>
          <input id="wake-model" class={styles.file} type="file" accept=".bin,application/octet-stream" disabled={!!busy || !phrase.trim()} onchange={uploadModel}>
          <p class="note">После загрузки модель сохранится в списке, дальше проверьте её голосом и включите.</p>
        </div>
      {:else if mode === "improve" && data}
        <div class="f">
          <label for="improve-pick">Какую улучшаем</label>
          <select id="improve-pick" value={improveId} onchange={(event) => pickImprove(event.currentTarget.value)}>
            {#each data.profiles as profile (profile.id)}
              <option value={profile.id}>{modelLabel(profile)}</option>
            {/each}
          </select>
          <p class="note">Вы запишете новые примеры, из них получится новая модель. Старая останется: сравните их проверкой и оставьте лучшую.</p>
        </div>
      {:else}
        <div class="f">
          <label for="wake-phrase">Слово или фраза</label>
          <input id="wake-phrase" type="text" maxlength="48" autocomplete="off" placeholder="Своё слово" bind:this={phraseInput} bind:value={phrase}>
          <p class="note">Подходят длинные чёткие слова из 2–3 слогов: «Пятница», «Оптимус», «Аркадий». Короткие вроде «Эй» или «Дом» колонка будет путать с обычной речью.</p>
        </div>
      {/if}
      <div class="row">
        <button class="btn" type="button" onclick={() => (step = "check")}>Назад</button>
        {#if mode !== "ready"}<button class="btn primary" type="button" disabled={!canAdvanceFromPhrase || !!busy} onclick={goRecord}>Далее</button>{/if}
        {#if mode !== "ready" && !canAdvanceFromPhrase}<span class="note">Введите слово или фразу.</span>{/if}
      </div>
    </div>
  {:else if step === "record"}
    <div class={styles.panel}>
      <h3>Запись голоса</h3>
      <p class="note">Записи идут по очереди, по одной: сначала 10 раз скажите «{phrase.trim()}», потом 3 раза любую другую фразу без слова «{phrase.trim()}» (это «фон», по нему колонка учится не срабатывать зря). Колонка должна молчать.</p>
      <progress class="bar" max={totalSamples} value={samples.length} aria-label="Записано {samples.length} из {totalSamples}"></progress>
      <p class={styles.instruction} role="status">
        {#if busy === "record"}{prompt}
        {:else if complete}Все {totalSamples} записей готовы.
        {:else if next < positives}«{phrase.trim()}», запись {next + 1} из {positives}: {positiveTips[next]}
        {:else}Фон {next - positives + 1} из {negatives}: {negativeTips[next - positives]}{/if}
      </p>
      <div class={styles.chips} role="group" aria-label="Записи">
        {#each Array.from({ length: totalSamples }, (_, i) => i) as index (index)}
          <button type="button" class={[styles.chip, index >= positives && styles.bg, samples[index] && styles.has, index === selected && samples[index] && styles.sel]}
            disabled={!samples[index] || !!busy} aria-label={sampleLabel(index, phrase.trim()) + (samples[index] ? ", записано" : ", не записано")}
            aria-pressed={index === selected && Boolean(samples[index])} onclick={() => listen(index)}>
            {index < positives ? index + 1 : "Ф" + (index - positives + 1)}
          </button>
        {/each}
      </div>
      <div class="row">
        <button class="btn primary" type="button" disabled={!!busy || complete} onclick={() => record(next)}>
          {busy === "record" ? "Идёт запись…" : complete ? "Записано" : next < positives ? `Записать «${phrase.trim()}» ${next + 1}` : `Записать фон ${next - positives + 1}`}
        </button>
        {#if samples[selected]}
          <button class="btn" type="button" disabled={!!busy} onclick={() => record(selected)}>Перезаписать {sampleLabel(selected, phrase.trim())}</button>
        {/if}
      </div>
      {#if badSample !== null && !busy}
        <p class="err" role="alert">Запись {sampleLabel(badSample, phrase.trim())}: перезапишите с короткой паузой до и после. Остальные записи сохранены.</p>
      {/if}
      {#if previewUrl}
        <audio bind:this={audio} class={styles.audio} src={previewUrl} controls preload="metadata" aria-label="Прослушать запись"></audio>
      {/if}
      <div class="row">
        <button class="btn" type="button" disabled={!!busy} onclick={() => (step = "phrase")}>Назад</button>
        <button class="btn primary" type="button" disabled={!complete || !!busy} onclick={() => { step = "train"; }}>Далее</button>
        {#if !complete}<span class="note">Осталось записей: {totalSamples - samples.length}.</span>{/if}
      </div>
    </div>
  {:else if step === "train"}
    <div class={styles.panel}>
      <h3>Обучение модели</h3>
      <p class="note">Фраза «{phrase.trim()}»: {positives} записей и {negatives} фоновых. Обучение занимает несколько секунд, колонка в это время продолжает работать.</p>
      <p class="muted" role="status">{busy === "train" ? "Обучаю и проверяю модель…" : "Нажмите «Обучить», когда записи вас устраивают."}</p>
      <div class="row">
        <button class="btn" type="button" disabled={!!busy} onclick={() => (step = "record")}>Назад к записям</button>
        <button class="btn primary" type="button" disabled={!!busy || !complete} onclick={train}>{busy === "train" ? "Обучаю…" : "Обучить"}</button>
      </div>
    </div>
  {:else}
    <div class={styles.panel}>
      <h3>Готово{trained ? `: «${trained.phrase}»` : ""}</h3>
      <p class="note">Модель сохранена. Проверьте её и включите.</p>
      {#if trained}
        <div class="row">
          <button class="btn" type="button" disabled={!!busy} onclick={testTrained}>{busy === "test" ? "Слушаю…" : "Проверить голосом"}</button>
          <span role="status" class="muted">{testResult}</span>
        </div>
        <div class="row">
          <button class="btn primary" type="button" disabled={!!busy || active} onclick={activate}>{active ? "Фраза включена" : `Включить «${trained?.phrase}»`}</button>
          <a class="btn" href="/profiles">Назначить ассистенту</a>
        </div>
        <p class="note">«Активная фраза» заменяет стандартное «Джарвис» на «{trained.phrase}». Фразу можно оставить неактивной и отметить в настройках нужного ассистента.</p>
      {/if}
      <div class={styles.next}>
        <b>Что дальше</b>
        <div class="row">
          <button class="btn" type="button" disabled={!!busy} onclick={() => restart("new")}>Обучить новую фразу</button>
          {#if trained}
            <button class="btn" type="button" disabled={!!busy} onclick={() => restart("improve")}>Улучшить «{trained.phrase}»</button>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</section>

{#if pluginReady && data && (step === "check" || step === "done")}
  <section class="sec">
    <div class="sec-h">
      <h2>Сохранённые фразы</h2>
      <p>Выбор активной модели, проверка и удаление.</p>
    </div>
    <div class={["sec-b", styles.fields]}>
      <div class="stack">
        <div class="f">
          <label for="wake-pick">Активная фраза</label>
          <select id="wake-pick" value={data.selected} disabled={!!busy} onchange={changeProfile}>
            {#each data.profiles as profile (profile.id)}
              <option value={profile.id}>{modelLabel(profile)}</option>
            {/each}
          </select>
        </div>
        {#each data.profiles.filter((profile) => profile.id) as profile (profile.id)}
          {@const owner = ownerOf(profile)}
          <div class="row">
            <span class={styles.savedPhrase}>{profile.phrase}{#if owner} <small class="muted">→ {owner.name}</small>{/if}</span>
            <button class="btn sm" type="button" disabled={!!busy} onclick={() => testProfile(profile)}>Проверить</button>
            <span role="status">{results.get(profile.id) || ""}</span>
            <button class="btn sm" type="button" disabled={!!busy} onclick={() => removeProfile(profile, owner)}>Удалить</button>
          </div>
        {/each}
      </div>
    </div>
  </section>
{:else if loadError}
  <p class="err" role="alert">{loadError}</p>
{/if}
