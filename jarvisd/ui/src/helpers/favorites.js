// Что можно вынести кнопкой на главную. Ворота, гараж и замки сюда не попадают: это кнопка без
// подтверждения. «Свет в гараже» — свет, а не гараж.
const LOCKS = /ворот|калитк|замок|замк|(^|[^a-z])(gate|lock|unlock)/i;
const GARAGE = /гараж|garage/i;
const LIGHT = /свет|ламп|люстр|light|lamp/i;

const risky = (text) => LOCKS.test(text) || (GARAGE.test(text) && !LIGHT.test(text));

export function favoriteChoices(entities, scenarios, devices = []) {
  const byId = new Map(entities.map((e) => [e.entity_id, e]));
  const unsafe = (id) => {
    const e = byId.get(id);
    const [domain] = id.split(".");
    if (domain === "lock" || (domain === "cover" && ["garage", "gate", "door"].includes(e?.attributes?.device_class))) return true;
    return risky(`${e?.name || ""} ${id}`);
  };
  // У сцены Home Assistant перечисляет, что она трогает; содержимое скрипта не видно — только название.
  const safe = (id) => !unsafe(id) && ![byId.get(id)?.attributes?.entity_id || []].flat().some(unsafe);

  const home = entities
    .filter((e) => /^(scene|script)\./.test(e.entity_id) && !e.excluded && safe(e.entity_id))
    .map((e) => ({ id: e.entity_id, name: e.name, group: "Home Assistant" }))
    .sort((a, b) => a.name.localeCompare(b.name, "ru"));
  // Свой сценарий может звать другой сценарий или устройства колонки — проверяем и их.
  const unsafeScenario = (s, seen = new Set()) => {
    if (!s || seen.has(s.id)) return false;
    seen.add(s.id);
    return risky(s.name) || (s.actions || []).some((a) =>
      (a.type !== "say" && risky(a.text || "")) ||
      (a.entities || []).some(unsafe) ||
      (a.devices || []).some((id) => risky(devices.find((d) => d.id === id)?.name || "")) ||
      (a.type === "scenario" && unsafeScenario(scenarios.find((x) => x.id === a.id), seen)));
  };
  const own = scenarios
    .filter((s) => s.enabled && !unsafeScenario(s))
    .map((s) => ({ id: "home:" + s.id, name: s.name, group: "На колонке" }));
  return [...home, ...own];
}
