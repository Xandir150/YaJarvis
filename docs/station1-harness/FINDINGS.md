# Находки и устройство (почему сделано именно так)

## Платформа
- Станция 1: Allwinner H6 (`sun50iw1p1`), Android 6.0.1, ядро 3.10.65, 1 ГБ ОЗУ (свободно ~50 МБ + ~330 МБ кеша),
  `/system` только для чтения, `/data` ~1 ГБ. Супервизор Алисы `quasar_launcher2` читает `launch.json` один раз при старте.
  Дети: `maind --telemetry|--fluent-bitd|--platformd|--mediad|--updatesd`. `platformd` — голос и микрофон Алисы.
- Root: SSH (dropbear AliceBridge) с полными capabilities. ADB-оболочка — пользователь `shell`, `su 0` даёт uid 0 без
  capabilities (нет mount, нет обхода прав). `adb root` ничего не даёт. Агент AliceBridge перезапускает `adbd`, пока подключён клиент.
- Автозапуск: `/system/etc/rc.local` (init) → `/data/dropbear/start.sh` (AliceBridge) → наша строка `jarvisd.sh boot` перед
  `onboot.sh`, который стартует Алису.
- Блочное устройство `system` защищено от записи (`blockdev --setro`); обычный `remount,rw` «успешен», но запись падает
  (нужен `blockdev --setrw`). Мы этим не пользуемся.

## Микрофон
- `libyandex_evil.so` экспортирует `YandexVqeC_GetOutputChannelData`. Канал `kind=6, index=0` — обработанный (VQE) звук,
  16 кГц моно, кадры по 1024 отсчётов; остальные каналы: `7:0..5` (сырые микрофоны), `9:0`, `2:0`. Совпадает с умолчанием YaJarvis.
- `vqe_tap.so` вешается `LD_PRELOAD` в процесс, чей `argv[0]` называется ровно `maind` с `--platformd`; поэтому настоящий
  бинарник лежит как `/data/opt/jarvisd/real/maind` (копия), обёртка подменяет `/system/vendor/quasar/maind` bind-mount'ом.
- Формат в сокет: датаграммы по 160 отсчётов (10 мс) s16le без заголовка, ~100 пакетов/с.
- Детектор слова: ~12–14% одного ядра (после оптимизации; было ~21%); память `jarvisd` ~9–10 МБ, 19 потоков.

## Звук
- `aplay` нет. Вывод через OpenSL ES (`android-pcm`), AudioFlinger смешивает с Алисой, поток идёт на `card1/pcm0p` (48 кГц, S32, стерео).

## Яндекс: озвучка, распознавание (анонимно, без ключей)
- Сервер: `wss://uniproxy.alice.yandex.net/uni.ws`. Прошивка использует protobuf «Alice API» + zstd (описание: hackalice.me
  «internals/voice», proto: `v3rt3p/quasar-protos`); старый JSON-протокол принимает анонимные подключения (мы им пользуемся).
- TTS: событие `TTS.Generate`, `voice` (zahar, ermil, jane, omazh и др., всего 13), формат `audio/x-pcm;bit=16;rate=24000`.
  Эмоции (`emotion`/`role`) принимаются, но звук не меняют (замер на 7 голосах) → у голосов станции список эмоций пуст.
  Роли официальной таблицы работают только в облачном SpeechKit с ключом (в проект сознательно не включён).
- ASR: событие `ASR.Recognize`, `topic: quasar-general`, 16 кГц PCM кадрами по 100 мс, **`partial_results: true` обязателен**
  (иначе реплики ~20 с приходят пустыми), итог — `ASR.Result` с `endOfUtt`. Тишина может дать случайное слово: нужен VAD.
- Запасной путь озвучки: локальный IPC Алисы `127.0.0.1:9875`, команда `START_VOCALIZE` с полем `Voice` (звук играет сама Алиса).
- Анонимный сервер недокументирован: возможны лимиты или токен.

## Плагины
- Rust-плагины проверяются по ELF (`plugins/process.rs::check_binary`, архитектура `android-arm64` = aarch64); манифест `arch`
  должен совпадать с `jarvis_station::arch()`. Загрузка `.zip` для официальных id запрещена, нужен путь через релиз.

## Anthropic / Claude (проверено по официальным страницам, декабрь 2026)
- Вход «как клиент Claude.ai» из стороннего кода запрещён (`code.claude.com/docs/en/legal-and-compliance`); «Sign in with Claude»
  даёт только личность; подписка — только в приложениях Anthropic и немодифицированном Claude Code. «Usage credits» для сторонних
  инструментов — по усмотрению Anthropic.
- `ant auth login --no-browser` (Claude Console, оплата по API) печатает ссылку и ждёт код; токен в
  `~/.config/anthropic/credentials/<профиль>.json`, SDK и `ant` читают его сами.
- Claude Code: `claude -p` (безголовый режим), Remote Control (`claude remote-control`, нужен вход claude.ai, токены
  `setup-token` не подходят), MCP (`claude mcp serve` отдаёт инструменты Claude Code), хуки событий. Исходники клиента закрыты
  (`All rights reserved`), SDK Anthropic открыты (Apache-2.0/MIT).
- Отвергнуто: Bluetooth-мост `claude-desktop-buddy` (BLE на станции не вариант), `ant` на самой станции (нет браузера и памяти).

## Железо и безопасность
- Задокументированные грабли и числа выше; ресурсы: станция потянет короткие вызовы по сети, но не Claude Code CLI.
