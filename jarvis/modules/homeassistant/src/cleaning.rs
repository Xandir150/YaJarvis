//! Tehdom accepts a mode on the room command itself. Never write the persistent
//! select: an unqualified command must keep using the home's current settings.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Sweep,
    Mop,
    Both,
}

impl Mode {
    pub(crate) fn from_speech(text: &str) -> Option<Self> {
        let mut sweep = false;
        let mut mop = false;
        for word in text.split_whitespace() {
            match word {
                "пропылесось" | "пропылесосить" | "пылесось" | "пылесосить" | "подмети"
                | "сухая" | "сухую" | "сухой" | "насухо" => sweep = true,
                "помой" | "вымой" | "протри" | "помыть" | "вымыть" | "мойка" | "мойку"
                | "мойкой" | "мойки" | "мытья" | "мытье" | "мытьем" | "влажная" | "влажную" | "влажной"
                | "мокрую" => mop = true,
                "комбинированную" | "комбинированная" | "совмещенную" => return Some(Self::Both),
                _ => {}
            }
        }
        match (sweep, mop) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Sweep),
            (false, true) => Some(Self::Mop),
            _ => None,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Sweep => ";sweep",
            Self::Mop => ";mop",
            Self::Both => ";both",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Sweep => "сухую уборку",
            Self::Mop => "мытьё пола",
            Self::Both => "сухую и влажную уборку",
        }
    }
}

// Identify the Tehdom extension by the robot's own companion entities.
// Other HA integrations also have text.*_start_vacuum_room_sweep.
pub(crate) fn target<'a>(vacuum: &str, entities: &'a [Entity]) -> Option<&'a str> {
    let slug = vacuum.strip_prefix("vacuum.")?;
    let selector = format!("select.{slug}_cleaning_mode");
    let options = entities.iter().find(|e| e.entity_id == selector)?
        .attributes["options"].as_array()?;
    if !["sweep", "mop", "both"].iter().all(|m| options.iter().any(|v| v == m)) {
        return None;
    }
    let id = format!("text.{slug}_start_vacuum_room_sweep");
    let action = entities.iter().find(|e| e.entity_id == id)?;
    Some(&action.entity_id)
}

impl Client {
    pub(crate) async fn clean_with_mode(
        &self,
        vacuum: &str,
        entities: &[Entity],
        rooms: &[&Room],
        mode: Mode,
    ) -> Result<String, String> {
        let action = target(vacuum, entities)
            .ok_or("Не могу выбрать режим уборки у этого пылесоса.")?;
        if entities.iter().any(|e| (e.entity_id == action || e.entity_id == vacuum) && e.state == "unavailable") {
            return Err("Не могу запустить уборку. Пылесос недоступен.".into());
        }
        if rooms.iter().any(|r| r.vacuum != vacuum || r.entity != action) {
            return Err("Не могу задать один режим для этих комнат.".into());
        }
        let sensor = format!("sensor.{}_room_information", &vacuum["vacuum.".len()..]);
        let map = entities.iter().find(|e| e.entity_id == sensor && e.state != "unavailable")
            .and_then(rooms::parse_rooms)
            .ok_or("Не получилось прочитать карту комнат пылесоса.")?;
        // vacuum.start cannot carry a mode. For an explicit whole-home start
        // take all rooms on the current map, including those without an alias.
        let id_of = |room: &rooms::MapRoom| {
            room.id.as_u64().or_else(|| room.id.as_str()?.parse().ok())
                .filter(|id| *id > 0).map(|id| id.to_string())
                .ok_or("Не удалось определить номер комнаты на карте.")
        };
        let mut ids = Vec::new();
        if rooms.is_empty() {
            for room in &map.rooms {
                ids.push(id_of(room)?);
            }
        } else {
            for r in rooms {
                let mut matches = map.rooms.iter().filter(|room| {
                    if !r.info_room.is_empty() {
                        r.info_room == room.name
                    } else {
                        id_of(room).is_ok_and(|id| id == r.room_ids)
                    }
                });
                let Some(room) = matches.next().filter(|_| matches.next().is_none()) else {
                    return Err("Не нашёл однозначного соответствия на карте. Обнови список комнат пылесоса.".into());
                };
                let id = id_of(room)?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let value = format!("'{}{}'", ids.join(","), mode.suffix());
        self.service("text", "set_value", json!({"entity_id":action,"value":value}))
            .await.map_err(|e| format!("Команда не выполнена: {e}"))?;
        self.cache.lock().unwrap().fetched = None;
        let scope = if rooms.is_empty() {
            "во всех комнатах".to_string()
        } else {
            rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")
        };
        Ok(format!("Передал пылесосу команду на {} — {scope}.", mode.label()))
    }
}
