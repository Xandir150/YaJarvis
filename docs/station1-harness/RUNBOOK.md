# Runbook: сборка, установка, проверка, откат

Все скрипты в `scripts/station1/`. Перед использованием: `export STATION_IP=<адрес станции>` и (если ключ нестандартный)
`export STATION_KEY=$HOME/.ssh/<ключ>`; для установщика `JARVIS_SETUP_SSH_KEY` берётся из `STATION_KEY`.

## Окружение сборки (Mac)
- Rust: `source $HOME/.cargo/env` (rustup, цель `aarch64-linux-android`), Android NDK r25+ (`ANDROID_NDK_HOME`),
  cmake, ninja, node/npm (панель). Готовые переменные: `scripts/station1/env-android.sh` (подгоняется под путь NDK).
- Каталог `jarvis/target` — кеш, не удалять (холодная сборка >10 мин). `nice -n 15`, `CARGO_BUILD_JOBS=6`, чтобы Mac не грелся.
- Тесты ядра на Linux (в Mac не собираются: Linux-вызовы): Docker `rust:1-bookworm`, тома под кеш; команда в `scripts/station1/test-linux.sh`.
- Тесты установщика/станционной библиотеки/DSP идут на Mac: `cd jarvis && cargo test -p jarvis-setup -p jarvis-dsp`,
  `cargo test -p jarvis-station --lib`.

## Сборка пакета для станции
`scripts/station1/build-android.sh` = `STATION_ARCHES=android-arm64 STATION_CORE_ONLY=1 sh build.sh` (собирает панель,
ядро `jarvisd`, `jarvis-supervisor`, `vqe_tap-arm64.so`, `mini1-pcm` из `android-pcm.c`, кладёт `station-android-arm64.zip`,
`jarvisd-android-arm64`, `SHA256SUMS` в `build/release/`). Без `STATION_CORE_ONLY=1` собираются и 7 Rust-плагинов
(`plugin-<id>-android-arm64.zip`).

## Установка на станцию (по SSH)
`scripts/station1/deploy.sh` запускает локальный установщик `jarvis-setup` (из `jarvis/target/debug`) с
`JARVIS_SETUP_PAYLOAD=build/release` и проходит его HTTP API: `check` → `install` → ожидание. Установщик сам:
кладёт файлы в `/data/opt/jarvisd`, дописывает строку автозапуска в `/data/dropbear/start.sh` (идемпотентно, бэкап
`/data/quasar/dropbear-start.sh.before-jarvis`), перезапускает `jarvisd`; хук микрофона (bind-mount обёртки `maind`)
ставит `jarvisd.sh boot`. Голосовой процесс Алисы перезапускается только если библиотека тапа изменилась (правило 10 минут).
Ключ SSH: переменная `JARVIS_SETUP_SSH_KEY` (в списке по умолчанию только `id_ed25519`, `id_ecdsa`, `id_rsa`).

## Выкатка одной командой (`scripts/station1/release.sh`)
Сборка → замена ядра → проверка запуска и `/healthz` → при неудаче возврат `jarvisd.prev`. Замену, проверку и откат делает
сама станция (`remote-swap.sh`), обрыв связи с компьютером им не мешает. Защита `guard.sh` та же, что у `push-core.sh`.
Проверка скриптов без станции: `scripts/station1/test-release.sh`.

## Быстрое обновление: только ядро (`scripts/station1/push-core.sh`)
**По умолчанию для мелких несистемных правок** (панель, ядро): владелец просил не гонять полную установку.
Скрипт кладёт на станцию один файл `jarvisd` (панель встроена в него), сверяет контрольную сумму, сохраняет прежний как
`jarvisd.prev` и перезапускает только `jarvisd`. Алиса, тап микрофона, `jarvisd.sh`, модели и автозапуск не затрагиваются.
Полная установка (`deploy.sh`) нужна, только если менялись `vqe_tap`, `jarvisd.sh`, `mini1-pcm`, модели или автозапуск.

## Проверка (`scripts/station1/status.sh`)
Показывает: `jarvisd.sh status`, `platformd` (ppid должен быть `quasar_launcher2`, `tap>0`, `deleted=0`), состояние микрофона
(`/proc/asound/card2/pcm0c/sub0/status`), Wi-Fi, нагрузку. Плюс `curl http://$STATION_IP:8080/healthz` → `mic:true`.

## Откат и снятие
- Полное удаление: через установщик (uninstall) или `sh /data/opt/jarvisd/jarvisd.sh uninstall` на станции (снимает
  bind-mount, убирает строку из `start.sh`, удаляет `/data/opt/jarvisd`, `/dev/jarvisd`; Алису не перезагружает).
- Быстрый откат хука без удаления: `umount /system/vendor/quasar/maind` (busybox) и `kill -9` голосового процесса (правило
  10 минут). Перезагрузка станции тоже снимает все монтирования.
- Сброс пароля панели: `scripts/station1/reset-panel-password.sh` (чистит хэш в `settings.json` и перезапускает только
  `jarvisd`; новый пароль можно задать в первые 30 минут).

## Журнал, сторож, ночное обслуживание
- Забрать журнал одной командой: `STATION_IP=<адрес> scripts/station1/pull-logs.sh` → `build/logs/…txt`. Внутри
  сохранённый журнал (переживает перезагрузку: `journal/` в папке данных, два файла по 256 КБ, запись не чаще раза в
  5 минут), хвост перед последней остановкой и текущий запуск; ключи, пароли и адреса вырезаны.
- Сторож перезапускает только `jarvisd` (пропал микрофон на 3 минуты или панель не отвечает): не чаще раза в полчаса,
  не больше трёх раз за загрузку. По умолчанию выключен, включается переключателем «Сторож» в панели.
- Ночью (расписание ночного режима, без него 3–5 часов): копия настроек в `backups/` (права 600, пять последних),
  самопроверка и подъём упавших плагинов. Итог в отчёте диагностики. Отключить: файл `no-maintenance`.

## Плагины (Rust) на Android
Апстрим выпускает плагины из своих репозиториев и без android-arm64, поэтому `homeassistant` и `vpn` собираются здесь
(`jarvis/station-plugins`).

Обновить установленный плагин на станции одной командой (как ядро: проверка запуска и откат, настройки не трогаются):

    STATION_IP=<адрес> scripts/station1/push-plugin.sh homeassistant
    STATION_IP=<адрес> scripts/station1/push-plugin.sh homeassistant --rollback   # вернуть прежний

Каталог в панели. Ядро из `build-android.sh` смотрит в релиз форка `station1-android-plugins`: записи из его `index.json`
заменяют одноимённые из каталога апстрима, Lua-плагины берутся из апстрима. Подготовить релиз:
`scripts/station1/publish-plugins.sh` (всё складывается в `build/release/plugins-release/`, наружу ничего не уходит).
Выложить: тот же скрипт с `--upload`. Это публичная выкладка — только с согласия владельца. Имя тега не должно подходить
под `v[0-9]*`, иначе на форке запустится `release.yml`. Скрипт переписывает пути сборки (`--remap-path-prefix`) и
отказывается от пакетов, в которых остался домашний каталог сборщика. Панель предлагает обновление, только если выросла
версия в манифесте плагина.

Без GitHub: раздать пакеты с компьютера в LAN (`scripts/station1/plugin-mirror.sh`) и собрать ядро с
`JARVIS_PLUGIN_ASSETS=http://<адрес>:8099`. Такая сборка локальная, в PR не идёт. Загрузка `.zip` из панели для
официальных id (`vpn`, `homeassistant`…) разрешена только для пакета, чья сумма есть в релизе.

## CI на форке
Actions включены. Тесты запускаются на push в ветки `main` или `rust` форка: `git push fork <ветка>:rust` (последний
прогон был успешен). `release.yml` по тегу `v*` собирает всё и создаёт публичный релиз — на форке
без нужды не запускать.

## Типичные ловушки
- `/tmp` нет: рантайм-каталог `/dev/jarvisd` (tmpfs). В PATH станции нет `awk`, `sha256sum` и т. п.: брать
  `/system/bin/busybox-smp` (в `jarvisd.sh` для этого функции-обёртки).
- Второй bind-mount того же файла распространяет подмонтирование на «пиров» и зацикливает запуск `maind`: настоящий `maind`
  держим **копией** в `/data/opt/jarvisd/real/maind`, а не вторым mount.
- `toolbox` на станции урезан (`cat -n`, `kill -0` в циклах `/proc` и т. п. ведут себя иначе); сложные проверки класть в
  файл `.sh` и запускать целиком, а не в одной строке ssh (кавычки и CR ломают).
- Предупреждение `WARNING: linker: ... DT_FLAGS_1` при запуске бинарников безвредно.
- Часы станции могут отставать при старте (до синхронизации времени), TLS-запросы в этот момент падают.
- Установщик определяет Android по `/system/bin/linker64` и `busybox-smp`, транспорт SSH выбирает автоматически.
