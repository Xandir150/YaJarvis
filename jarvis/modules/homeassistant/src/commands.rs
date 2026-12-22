use super::*;
pub(crate) fn room_mention(text: &str, name: &str) -> bool {
    let n = norm(name);
    let text = norm(text);
    let words: Vec<_> = text.split_whitespace().collect();
    let stem = |s: &str| {
        s.trim_end_matches(|c: char| "аяуюеёиыоьй".contains(c))
            .to_string()
    };
    !n.is_empty()
        && n.split_whitespace().all(|part| {
            words
                .iter()
                .any(|w| *w == part || (part.chars().count() >= 4 && stem(w) == stem(part)))
        })
}
pub(crate) fn binding_name(r: &Room, name: &str) -> bool {
    norm(&r.name) == norm(name) || r.aliases.iter().any(|a| norm(a) == norm(name))
}
pub(crate) fn binding_mention(text: &str, r: &Room) -> bool {
    room_mention(text, &r.name) || r.aliases.iter().any(|a| room_mention(text, a))
}

fn without_rooms(text: &str, rooms: &[Room]) -> String {
    text.split_whitespace().filter(|word| {
        !rooms.iter().any(|r| {
            std::iter::once(&r.name).chain(&r.aliases).any(|name| {
                room_mention(text, name) && norm(name).split_whitespace().any(|part| room_mention(word, part))
            })
        })
    }).collect::<Vec<_>>().join(" ")
}

// A mode alone can imply the entire map ("запусти влажную уборку").
// Unknown words might be a room name. Never silently widen that request.
fn whole_home(text: &str) -> bool {
    text.split_whitespace().all(|w| matches!(w,
        "включи" | "запусти" | "начни" | "сделай" | "убери" | "уберись" |
        "пылесос" | "пылик" | "робот" | "пылесоса" | "уборку" | "уборки" |
        "пропылесось" | "пылесось" | "помой" | "вымой" | "протри" | "подмети" |
        "пол" | "полы" | "весь" | "всю" | "все" | "всей" | "всем" | "всех" |
        "дом" | "доме" | "дому" | "квартиру" | "квартире" | "комнаты" | "комнатах" |
        "везде" | "повсюду" | "и" | "с" | "в" | "во" | "по" | "на" | "только" |
        "режим" | "режиме" | "дома" | "полов" | "мытья" | "мойки" | "робота" | "сухую" | "влажную" | "мокрую" | "комбинированную" |
        "совмещенную" | "сухой" | "влажной" | "мойку" | "мойкой" | "мытьем" | "мытье"
    )) && (!text.contains("комнат") || text.contains("все комнаты") || text.contains("всех комнатах"))
}

/// «пылесос на базу», «пылесос домой», «стоп пылесос» — команды без глагола.
fn robot_words_only(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.iter().any(|w| matches!(*w, "пылесос" | "пылесоса" | "пылик" | "робот"))
        && words.iter().any(|w| matches!(*w, "базу" | "зарядку" | "домой" | "стоп" | "паузу" | "пауза" | "старт"))
        && words.iter().all(|w| matches!(*w, "пылесос" | "пылесоса" | "пылесосу" | "пылик" | "робот" | "на" | "в" |
            "базу" | "зарядку" | "домой" | "стоп" | "паузу" | "пауза" | "старт" | "поставь" | "иди"))
}

pub(crate) fn floor_command(text: &str) -> bool {
    ["помой ", "вымой ", "протри ", "подмети ", "пылесось "].iter().any(|v| text.starts_with(v))
}

impl Client {
    pub(crate) fn intent(&self, text: &str) -> bool {
        if !self.cfg.ready() {
            return false;
        }
        let n = bare(text);
        if floor_command(&n) {
            return whole_home(&without_rooms(&n, &self.cfg.rooms));
        }
        if matches!(n.as_str(), "уберись" | "пропылесось" | "пылесось") || (n.starts_with("убери ") && whole_home(&n)) {
            return true;
        }
        if robot_words_only(&n) {
            return true;
        }
        if ![
            "сделай ",
            "включи ",
            "запусти ",
            "убери ",
            "пропылесось ",
            "начни ",
            "останови ",
            "выключи ",
            "выруби ",
            "отключи ",
            "прекрати ",
            "продолжи ",
            "приостанови ",
            "возобнови ",
            "поставь ",
            "верни ",
            "отправь ",
            "что с ",
            "где ",
            "как там ",
        ]
        .iter()
        .any(|v| n.starts_with(v))
        {
            return false;
        }
        ["пылесос", "пылик", "уборк"].iter().any(|w| n.contains(w))
            || ((n.starts_with("убери ") || n.starts_with("пропылесось "))
                && (self.cfg.rooms.iter().any(|r| binding_mention(&n, r))
                    || [
                        "кухн",
                        "спальн",
                        "комнат",
                        "гостин",
                        "коридор",
                        "прихож",
                        "ванн",
                        "туалет",
                        "кабинет",
                        " зал",
                    ]
                    .iter()
                    .any(|w| n.contains(w))))
    }
    pub(crate) async fn vacuum_command(&self, text: &str) -> String {
        let n = bare(text);
        if n.split_whitespace().count() > 18 || text.chars().any(char::is_control) {
            return "Скажи коротко, что сделать с пылесосом.".into();
        }
        let said = |word: &str| n.split_whitespace().any(|w| w == word);
        let mut action = if n.contains("на баз") || n.contains("на заряд") || said("домой") {
            "return_to_base"
        } else if n.contains("пауз") || said("приостанови") {
            "pause"
        } else if n.starts_with("верни ") {
            // «Верни пылесос» — на базу, а не начинать уборку.
            "return_to_base"
        } else if said("стоп") || ["останови ", "выключи ", "выруби ", "отключи ", "прекрати "]
            .iter()
            .any(|v| n.starts_with(v))
        {
            "stop"
        } else if ["где ", "что с ", "как там "]
            .iter()
            .any(|v| n.starts_with(v))
        {
            "status"
        } else {
            "start"
        };
        let entities = match self.catalog(false).await {
            Ok(v) => v,
            Err(e) => return e,
        };
        let vacuums: Vec<_> = entities.iter().filter(|e| e.domain() == "vacuum").collect();
        let matching: Vec<_> = vacuums
            .iter()
            .filter(|e| n.contains(&norm(e.name())))
            .collect();
        let active: Vec<_> = vacuums.iter().filter(|e| matches!(e.state.as_str(), "cleaning" | "returning")).collect();
        let entity = if vacuums.len() == 1 {
            vacuums[0].entity_id.as_str()
        } else if matching.len() == 1 {
            matching[0].entity_id.as_str()
        } else if matching.is_empty() && vacuums.iter().any(|e| e.entity_id == self.cfg.default_vacuum) {
            &self.cfg.default_vacuum
        } else if matching.is_empty() && active.len() == 1 && action == "stop" {
            active[0].entity_id.as_str()
        } else {
            ""
        };
        let mut rooms_matched: Vec<&str> = Vec::new();
        let mut mode = None;
        if action == "start" {
            if n.split_whitespace().any(|w| matches!(w, "не" | "кроме" | "или" | "без" | "через" | "если")) {
                return "Не запускаю уборку. Уточни комнаты и режим одной командой.".into();
            }
            let scope = if matching.len() == 1 {
                let name = norm(matching[0].name());
                format!(" {n} ").replace(&format!(" {name} "), " ").trim().to_string()
            } else {
                n.clone()
            };
            mode = cleaning::Mode::from_speech(&n);
            if mode.is_some() && !whole_home(&without_rooms(&scope, &self.cfg.rooms)) {
                return "Не понял, где и как убрать. Уточни комнату и режим.".into();
            }
            if let Some((first, second)) = n.split_once(" и ")
                && [first, second].iter().all(|part| self.cfg.rooms.iter().any(|r| binding_mention(part, r)))
                && let (Some(left), Some(right)) = (cleaning::Mode::from_speech(first), cleaning::Mode::from_speech(second))
                && left != right
            {
                return "Не запускаю разные режимы одновременно. Попроси убрать комнаты по отдельности.".into();
            }
            for r in &self.cfg.rooms {
                if binding_mention(&n, r)
                    && (entity.is_empty() || r.vacuum.is_empty() || r.vacuum == entity)
                    && !rooms_matched.contains(&r.name.as_str())
                {
                    rooms_matched.push(&r.name);
                }
            }
            if !rooms_matched.is_empty() {
                action = "clean_room";
            } else if !whole_home(&scope) && (mode.is_some() || n.starts_with("убери ")
                || [" в ", "кухн", "комнат", "спальн", "коридор", "гостин"]
                    .iter().any(|w| format!(" {n} ").contains(w)))
            {
                return "Не нашёл комнату в настройках уборки. Всю квартиру вместо неё не запускаю.".into();
            }
        }
        if entity.is_empty() && action != "clean_room" {
            return if vacuums.is_empty() {
                "В Home Assistant пока нет пылесоса."
            } else {
                "В Home Assistant несколько пылесосов. Назови нужный."
            }
            .into();
        }
        let mut payload = if rooms_matched.len() > 1 {
            json!({"entity_id": entity, "action": action, "rooms": rooms_matched})
        } else {
            json!({"entity_id": entity, "action": action, "room": rooms_matched.first().copied().unwrap_or("")})
        };
        if let Some(mode) = mode {
            // Ordinary HA used to accept «пропылесось» as a normal room command.
            let tehdom_room = self.cfg.rooms.iter().any(|r| {
                rooms_matched.contains(&r.name.as_str())
                    && (entity.is_empty() || r.vacuum == entity)
                    && cleaning::target(&r.vacuum, &entities).is_some()
            });
            if mode != cleaning::Mode::Sweep || cleaning::target(entity, &entities).is_some() || tehdom_room
            {
                payload["cleaning_mode"] = json!(mode);
            }
        }
        self.control(payload).await
    }
}
