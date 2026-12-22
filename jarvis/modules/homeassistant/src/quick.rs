//! Быстрые фразы без модели сверх общего разбора: сцены «включи сцену …», положение и
//! «народные» глаголы штор. Ворота, калитки, гараж и замки сюда не попадают.
use super::*;
use jarvis_home_common::parser::{is_cover_word, parse_ru_number, same_stem, stems};

/// «включи сцену кино», «запусти режим ночь», «сцена вечер» → «кино», «ночь», «вечер».
pub(crate) fn scene_request(bare: &str) -> Option<&str> {
    let rest = ["включи ", "запусти ", "активируй ", "поставь "]
        .iter()
        .find_map(|verb| bare.strip_prefix(verb))
        .unwrap_or(bare);
    ["сцену ", "сцена ", "сценарий ", "режим "].iter().find_map(|noun| rest.strip_prefix(noun))
}

/// Название целиком, в любом падеже: «включи доброе утро» — сцена «Доброе утро».
pub(crate) fn same_name(name: &str, said: &str) -> bool {
    if norm(name) == norm(said) {
        return true;
    }
    let (a, b) = (stems(name), stems(said));
    !a.is_empty() && a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| same_stem(x, y))
}

/// Сцена или скрипт, которыми открывают ворота или замки, по короткой фразе не запускаются.
pub(crate) fn dangerous_name(name: &str) -> bool {
    let n = norm(name);
    ["ворот", "калитк", "замок", "замк"].iter().any(|w| n.contains(w))
        || n.contains("гараж") && ["откр", "закр"].iter().any(|w| n.contains(w))
}

/// Привод ворот или гаража, даже если он выглядит как штора (cover).
pub(crate) fn is_gate(e: &Entity) -> bool {
    let n = norm(e.name());
    matches!(e.attributes["device_class"].as_str(), Some("garage" | "gate" | "door"))
        || n.contains("ворот")
        || n.contains("калитк")
        || n.contains("гараж") && !["штор", "жалюз", "рол", "занавес"].iter().any(|w| n.contains(w))
}

#[derive(Debug, PartialEq)]
pub(crate) struct CoverPhrase {
    /// Обычная фраза для общего разбора: «открой шторы в спальне».
    pub canonical: String,
    /// Положение 0–100 (100 — открыто); None — просто открыть или закрыть.
    pub position: Option<u8>,
}

/// «приоткрой шторы», «закрой жалюзи наполовину», «шторы на 30 процентов», «задерни шторы».
/// None — фраза не про шторы или общий разбор справится с ней сам.
pub(crate) fn cover_phrase(bare: &str) -> Option<CoverPhrase> {
    let mut words: Vec<&str> = bare.split_whitespace().collect();
    if words.iter().any(|w| matches!(*w, "не" | "через" | "потом" | "кроме" | "если" | "когда")) {
        return None;
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Verb { Open, Close, Ajar, Set }
    let verb_of = |w: &str| match w {
        "открой" | "открыть" | "подними" | "поднять" | "раздвинь" | "раздвинуть" => Some(Verb::Open),
        "закрой" | "закрыть" | "опусти" | "опустить" | "задвинь" | "задерни" | "задернуть" | "сдвинь"
        | "занавесь" | "зашторь" => Some(Verb::Close),
        "приоткрой" | "приоткрыть" => Some(Verb::Ajar),
        "поставь" | "установи" | "сделай" => Some(Verb::Set),
        _ => None,
    };
    // Глагол бывает и в конце: «шторы открой на половину».
    let at = words.iter().position(|w| verb_of(w).is_some())?;
    let said = words.remove(at);
    let verb = verb_of(said)?;
    let implied = matches!(said, "зашторь" | "занавесь");
    if !implied && !is_cover_word(&words.join(" ")) {
        return None;
    }
    let mut amount = None;
    let mut full = false;
    let mut rest: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let tail = &words[i..];
        let (value, used) = match tail {
            ["наполовину", ..] => (Some(50), 1),
            ["на", "половину", ..] => (Some(50), 2),
            ["на", "четверть", ..] => (Some(25), 2),
            ["на", "треть", ..] => (Some(33), 2),
            ["на", "три", "четверти", ..] => (Some(75), 3),
            ["полностью", ..] => (None, 1),
            ["до", "конца", ..] => (None, 2),
            ["на", number @ ..] => {
                let n = number.iter().take_while(|w| parse_ru_number(&[**w]).is_some()).count();
                match parse_ru_number(&number[..n]).filter(|v| n > 0 && (0..=100).contains(v)) {
                    Some(v) => {
                        let percent = number.get(n).is_some_and(|w| w.starts_with("процент"));
                        (Some(v as u8), 1 + n + usize::from(percent))
                    }
                    None => (None, 0),
                }
            }
            _ => (None, 0),
        };
        if used == 0 {
            rest.push(words[i]);
            i += 1;
        } else {
            full |= value.is_none();
            amount = amount.or(value);
            i += used;
        }
    }
    let position = match (verb, amount) {
        (Verb::Open, v) => v,
        // «Закрой на 30» — остаётся открытым на 70; «опусти наполовину» — 50.
        (Verb::Close, v) => v.map(|v| 100 - v),
        (Verb::Ajar, v) => Some(v.unwrap_or(25)),
        (Verb::Set, v) => Some(v?),
    };
    let common = matches!(said, "открой" | "открыть" | "подними" | "поднять" | "закрой" | "закрыть" | "опусти"
        | "опустить" | "задвинь");
    if position.is_none() && common && !full {
        return None;
    }
    if rest.is_empty() {
        rest.push("шторы");
    }
    let canonical_verb = if verb == Verb::Close { "закрой" } else { "открой" };
    Some(CoverPhrase { canonical: format!("{canonical_verb} {}", rest.join(" ")), position })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_requests_and_names() {
        assert_eq!(scene_request("включи сцену кино"), Some("кино"));
        assert_eq!(scene_request("запусти режим ночь"), Some("ночь"));
        assert_eq!(scene_request("сцена вечер"), Some("вечер"));
        assert_eq!(scene_request("включи свет"), None);
        assert!(same_name("Доброе утро", "доброе утро") && same_name("Ночь", "ночи"));
        assert!(!same_name("Ночь в детской", "ночь"));
        assert!(dangerous_name("Открыть ворота") && dangerous_name("Открыть гараж"));
        assert!(!dangerous_name("Свет в гараже"));
    }

    #[test]
    fn cover_phrases() {
        for (said, canonical, position) in [
            ("задерни шторы", "закрой шторы", None),
            ("раздвинь шторы в спальне", "открой шторы в спальне", None),
            ("зашторь в спальне", "закрой в спальне", None),
            ("зашторь", "закрой шторы", None),
            ("приоткрой шторы", "открой шторы", Some(25)),
            ("открой шторы наполовину", "открой шторы", Some(50)),
            ("открой шторы на 30 процентов в спальне", "открой шторы в спальне", Some(30)),
            ("закрой жалюзи на двадцать пять процентов", "закрой жалюзи", Some(75)),
            ("поставь шторы на 40", "открой шторы", Some(40)),
            ("шторы открой на половину", "открой шторы", Some(50)),
            ("открой шторы полностью", "открой шторы", None),
        ] {
            assert_eq!(cover_phrase(said), Some(CoverPhrase { canonical: canonical.into(), position }), "{said}");
        }
        for said in ["открой шторы", "закрой шторы в спальне", "открой ворота на 30", "поставь свет на 30",
            "открой шторы через час", "поставь таймер на 5", "открой", ""] {
            assert_eq!(cover_phrase(said), None, "{said}");
        }
    }
}
