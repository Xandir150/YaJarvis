# PR в newfpv/YaJarvis

PR открываются в статусе Draft (22.12.2026) и в Ready for review не переводятся без просьбы владельца. После слияния PR ветку удалить и подтянуть `main` в station1-integration.

| Заголовок PR | Черновик | PR |
|---|---|---|
| Музыка: «выключи через 30 минут» не выключает сразу | [текст](1-delayed-music-stop.md) | [newfpv/YaJarvis#162](https://github.com/newfpv/YaJarvis/pull/162) (`pr-delayed-music-stop`) |
| Будильник: повторяется, если не выключили; пропущенный не звонит, а сообщается | [текст](2-alarm-retry.md) | [newfpv/YaJarvis#163](https://github.com/newfpv/YaJarvis/pull/163) (`pr-alarm-retry`) |
| Панель: плашка «нет связи с колонкой» и подтверждение «Скрыть всё» | [текст](3-panel-offline.md) | [newfpv/YaJarvis#164](https://github.com/newfpv/YaJarvis/pull/164) (`pr-panel-offline`) |
| Home Assistant: без config API не предлагать создание, ждать настоящий ответ ИИ | [текст](4-ha-config-api.md) | [newfpv/YaJarvis#165](https://github.com/newfpv/YaJarvis/pull/165) (`pr-ha-config-api`) |
| Сценарии колонки: устройства Home Assistant галочками | [текст](5-ha-scenario-devices.md) | [newfpv/YaJarvis#166](https://github.com/newfpv/YaJarvis/pull/166) (`pr-ha-scenario-devices`) |
| Панель: кнопки сохранения и удаления не прилипают поверх списка | [текст](24-panel-savebar.md) | [newfpv/YaJarvis#167](https://github.com/newfpv/YaJarvis/pull/167) (`pr-panel-savebar`) |
| Отложенные действия: «выключи свет через 30 минут», список и отмена | [текст](6-delayed-actions.md) | [newfpv/YaJarvis#168](https://github.com/newfpv/YaJarvis/pull/168) (`pr-delayed-actions`) |
| Сценарии колонки голосом: создать, отключить, включить и удалить | [текст](7-voice-scenarios.md) | [newfpv/YaJarvis#169](https://github.com/newfpv/YaJarvis/pull/169) (`pr-voice-scenarios`) |
| Панель: после обновления колонки страница перечитывается сама | [текст](8-panel-reload.md) | [newfpv/YaJarvis#170](https://github.com/newfpv/YaJarvis/pull/170) (`pr-panel-reload`) |
| Панель: пароль не спрашивается снова, пока панелью пользуются | [текст](9-panel-session.md) | [newfpv/YaJarvis#171](https://github.com/newfpv/YaJarvis/pull/171) (`pr-panel-session`) |
| Панель: умный дом одним списком, настройки под шестерёнкой | [текст](10-panel-smart-home.md) | [newfpv/YaJarvis#172](https://github.com/newfpv/YaJarvis/pull/172) (`pr-panel-smart-home`) |
| Панель: спрашивать перед потерей несохранённых сценариев, комнат и фраз | [текст](11-panel-unsaved.md) | [newfpv/YaJarvis#173](https://github.com/newfpv/YaJarvis/pull/173) (`pr-panel-unsaved`) |
| Панель: «Микрофоны» и «Свет и часы» свёрнуты, ночник вынесен наверх | [текст](12-panel-folds.md) | [newfpv/YaJarvis#174](https://github.com/newfpv/YaJarvis/pull/174) (`pr-panel-folds`) |
| Панель: на телефоне «Умный дом» в нижней панели, а не в «Ещё» | [текст](13-panel-phone-nav.md) | [newfpv/YaJarvis#175](https://github.com/newfpv/YaJarvis/pull/175) (`pr-panel-phone-nav`) |
| Главная: кнопки любимых сцен, графики и логи свёрнуты | [текст](14-panel-favorites.md) | [newfpv/YaJarvis#176](https://github.com/newfpv/YaJarvis/pull/176) (`pr-panel-favorites`) |
| Панель: поиск по отдельным настройкам ведёт к строке и подсвечивает её | [текст](15-panel-settings-search.md) | [newfpv/YaJarvis#177](https://github.com/newfpv/YaJarvis/pull/177) (`pr-panel-settings-search`) |
| «Что я пропустил»: напоминания и объявления при «не беспокоить» и ночью не теряются | [текст](16-missed-notices.md) | [newfpv/YaJarvis#178](https://github.com/newfpv/YaJarvis/pull/178) (`pr-missed-notices`) |
| Двойное касание «Алисы» можно назначить на сцену Home Assistant | [текст](17-button-scene.md) | [newfpv/YaJarvis#179](https://github.com/newfpv/YaJarvis/pull/179) (`pr-button-scene`) |
| Будильник: свет и шторы заранее и сводка после выключения | [текст](18-alarm-prep.md) | [newfpv/YaJarvis#180](https://github.com/newfpv/YaJarvis/pull/180) (`pr-alarm-prep`) |
| Ночное обслуживание: копия настроек, самопроверка и подъём упавших плагинов | [текст](19-night-maintenance.md) | [newfpv/YaJarvis#181](https://github.com/newfpv/YaJarvis/pull/181) (`pr-night-maintenance`) |
| Сторож: jarvisd перезапускает сам себя, если пропал микрофон или зависла панель | [текст](20-watchdog.md) | [newfpv/YaJarvis#182](https://github.com/newfpv/YaJarvis/pull/182) (`pr-watchdog`) |
| Журнал переживает перезагрузку и выгружается одной командой, без секретов | [текст](21-persistent-log.md) | [newfpv/YaJarvis#183](https://github.com/newfpv/YaJarvis/pull/183) (`pr-persistent-log`) |
| Запасной аккаунт ChatGPT и запасной VPN-сервер подключаются сами | [текст](22-account-fallback.md) | [newfpv/YaJarvis#184](https://github.com/newfpv/YaJarvis/pull/184) (`pr-account-fallback`) |
| Яндекс Музыка: вход по коду, без копирования ссылки | [текст](23-yandex-code-login.md) | [newfpv/YaJarvis#185](https://github.com/newfpv/YaJarvis/pull/185) (`pr-yandex-code-login`) |
| Панель: своя иконка плагина видна в меню и поиске | [текст](25-panel-plugin-icon.md) | [newfpv/YaJarvis#227](https://github.com/newfpv/YaJarvis/pull/227) (`pr-panel-plugin-icon`) |
| Плагины: после удаления на колонке не остаётся данных и процессов | [текст](26-plugin-cleanup.md) | [newfpv/YaJarvis#231](https://github.com/newfpv/YaJarvis/pull/231) (`pr-plugin-cleanup`) |
