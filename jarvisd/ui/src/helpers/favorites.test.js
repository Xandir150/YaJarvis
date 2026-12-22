// node --test jarvisd/ui/src/helpers/favorites.test.js
import { test } from "node:test";
import assert from "node:assert/strict";
import { favoriteChoices } from "./favorites.js";

const e = (entity_id, name, attributes = {}) => ({ entity_id, name, attributes });
const entities = [
  e("light.hall", "Свет в гараже"),
  e("switch.relay_2", "Ворота"),
  e("cover.yard", "Въезд", { device_class: "gate" }),
  e("lock.front", "Дверь"),
  e("scene.evening", "Вечер", { entity_id: ["light.hall"] }),
  e("scene.arrive", "Приехали", { entity_id: ["light.hall", "cover.yard"] }),
  e("scene.night", "Ночь", { entity_id: ["lock.front"] }),
  e("scene.clock", "Часы", {}),
  e("scene.garage_light", "Свет в гараже"),
  e("script.gate", "Открыть ворота"),
  e("script.relay", "Выезд", { entity_id: ["switch.relay_2"] }),
  e("script.hidden", "Тихо"),
];
entities.at(-1).excluded = true;

test("на главную не попадают ворота, гараж, замки и скрытое", () => {
  assert.deepEqual(favoriteChoices(entities, []).map((c) => c.id).sort(),
    ["scene.clock", "scene.evening", "scene.garage_light"]);
});

test("свои сценарии с воротами или замком тоже", () => {
  const scenario = (id, name, actions) => ({ id, name, enabled: true, triggers: [], actions });
  const own = [
    scenario("s1", "Ужин", [{ type: "say", text: "Приятного аппетита" }]),
    scenario("s2", "Приезд", [{ type: "ha", entities: ["cover.yard"], command: { on: true } }]),
    scenario("s3", "Выезд", [{ type: "command", text: "открой ворота" }]),
    { ...scenario("s4", "Выключенный", []), enabled: false },
  ];
  own.push(
    scenario("s5", "Цепочка", [{ type: "scenario", id: "s2" }]),
    scenario("s6", "Петля", [{ type: "scenario", id: "s6" }]),
    scenario("s7", "Проезд", [{ type: "device", devices: ["z1"], command: { on: true } }]),
    scenario("s8", "Прощание", [{ type: "say", text: "Не забудь закрыть ворота" }]),
  );
  const devices = [{ id: "z1", name: "Реле ворот" }];
  assert.deepEqual(favoriteChoices(entities, own, devices).map((c) => c.id).filter((id) => id.startsWith("home:")),
    ["home:s1", "home:s6", "home:s8"]);
});
