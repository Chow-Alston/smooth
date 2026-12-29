//! Parsers for the few things that come from the network, and for Steam's own files.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

impl Town {
    pub fn around(lat: f64, lon: f64) -> Town {
        let round = |v: f64| (v * 100.0).round() / 100.0;
        Town { name: String::new(), region: String::new(), lat: round(lat), lon: round(lon) }
    }
}

const BIG: u64 = 10_000;
const NEAR: f64 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct Find {
    pub town: Town,
    rank: u8,
}

fn folded(s: &str) -> String {
    s.chars().map(crate::search::fold).collect()
}
fn region(parts: &[&str], name: &str) -> String {
    let mut v: Vec<&str> = vec![];
    for p in parts {
        if !p.is_empty() && *p != name && !v.contains(p) {
            v.push(p);
        }
    }
    v.join(", ")
}

/// Open-Meteo's geocoding answer: every town of that name, so the user can pick.
pub fn towns(json: &str, query: &str) -> Vec<Find> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let query = folded(query.trim());
    let one = |t: &Value| {
        let s = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or("");
        let (name, kind) = (s("name"), s("feature_code"));
        if !kind.is_empty() && !kind.starts_with("PPL") {
            return None;
        }
        let big = matches!(kind, "PPLC" | "PPLA" | "PPLA2") || t.get("population").and_then(Value::as_u64).is_some_and(|p| p >= BIG);
        let rank = if big && folded(name).starts_with(&query) { 0 } else { 2 };
        let within = if rank == 0 { "" } else { s("admin2") };
        Some(Find { town: Town { name: name.into(), region: region(&[within, s("admin1"), s("country")], ""), lat: t["latitude"].as_f64()?, lon: t["longitude"].as_f64()? }, rank })
    };
    v["results"].as_array().into_iter().flatten().filter_map(one).collect()
}
pub fn places(json: &str) -> Vec<Find> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let one = |f: &Value| {
        let s = |k: &str| f["properties"].get(k).and_then(Value::as_str).unwrap_or("");
        let rank = match (s("type"), s("osm_value")) {
            (_, "village" | "hamlet" | "suburb" | "quarter" | "neighbourhood") => 2,
            ("city", _) | (_, "borough") => 0,
            ("county", _) => 1,
            _ => 2,
        };
        let name = Some(s("name")).filter(|n| !n.is_empty())?;
        let at = f["geometry"]["coordinates"].as_array()?;
        Some(Find { town: Town { name: name.into(), region: region(&[s("city"), s("county"), s("state"), s("country")], name), lat: at.get(1)?.as_f64()?, lon: at.first()?.as_f64()? }, rank })
    };
    v["features"].as_array().into_iter().flatten().filter_map(one).collect()
}
pub fn sure(v: &[Find]) -> bool {
    v.iter().any(|f| f.rank == 0)
}
pub fn best(mut v: Vec<Find>) -> Vec<Town> {
    v.sort_by_key(|f| f.rank);
    let mut out: Vec<Town> = vec![];
    for t in v.into_iter().map(|f| f.town) {
        let same = |o: &Town| folded(&o.name) == folded(&t.name) && (o.lat - t.lat).abs() < NEAR && (o.lon - t.lon).abs() < NEAR;
        if !out.iter().any(same) {
            out.push(t);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

pub fn sky(code: i64) -> Sky {
    match code {
        0 | 1 => Sky::Clear,
        2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95.. => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub feels: f32,
    pub wind: f32,
    pub humidity: f32,
    pub sky: Sky,
    pub day: bool,
    /// Local hour, temperature, sky, chance of rain.
    pub hours: Vec<(u8, f32, Sky, f32)>,
    /// Date, low, high, sky.
    pub days: Vec<(Date, f32, f32, Sky)>,
}

pub fn weather(json: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let f = |x: &Value| x.as_f64().unwrap_or(0.0) as f32;
    let now = c["time"].as_str()?;
    let h = &v["hourly"];
    let hours = h["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, t)| t.as_str().is_some_and(|t| t >= now.get(..13).unwrap_or(now)))
        .take(24)
        .filter_map(|(i, t)| Some((t.as_str()?.get(11..13)?.parse().ok()?, f(&h["temperature_2m"][i]), sky(h["weather_code"][i].as_i64()?), f(&h["precipitation_probability"][i]))))
        .collect();
    let d = &v["daily"];
    let days = d["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((Date::parse(t.as_str()?)?, f(&d["temperature_2m_min"][i]), f(&d["temperature_2m_max"][i]), sky(d["weather_code"][i].as_i64()?))))
        .collect();
    Some(Weather {
        temp: c["temperature_2m"].as_f64()? as f32,
        feels: c["apparent_temperature"].as_f64()? as f32,
        wind: c["wind_speed_10m"].as_f64()? as f32,
        humidity: c["relative_humidity_2m"].as_f64()? as f32,
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        hours,
        days,
    })
}

/// The address to fetch a calendar from. `webcal` is what links call it that are meant for a calendar program.
pub fn calendar(typed: &str) -> Option<String> {
    let (scheme, rest) = typed.trim().split_once("://")?;
    let secure = ["https", "webcal", "webcals"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    (secure && !rest.is_empty()).then(|| format!("https://{rest}"))
}

/// A username, @mention or pasted GitHub profile address.
pub fn github_user(text: &str) -> &str {
    let path = text.split_once(['?', '#']).map_or(text, |(path, _)| path);
    path.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("")
}

/// The public contributions calendar of a GitHub profile: `(date, level 0-4, count)`, oldest first.
pub fn contributions(html: &str) -> Vec<(Date, u8, u32)> {
    let attr = |tag: &str, k: &str| -> Option<String> {
        let s = tag.find(&format!("{k}=\""))? + k.len() + 2;
        Some(tag[s..].split('"').next()?.to_string())
    };
    let mut counts = std::collections::HashMap::new();
    for t in html.split("<tool-tip").skip(1) {
        let (Some(id), Some(text)) = (attr(t.split('>').next().unwrap_or(""), "for"), t.split('>').nth(1)) else { continue };
        let n = text.trim_start().split(' ').next().unwrap_or("").replace(',', "").parse::<u32>().unwrap_or(0);
        counts.insert(id, n);
    }
    let mut out: Vec<_> = html
        .split("<td")
        .skip(1)
        .filter_map(|t| {
            let tag = t.split('>').next()?;
            let date = Date::parse(&attr(tag, "data-date")?)?;
            let n = attr(tag, "id").and_then(|id| counts.get(&id).copied()).unwrap_or(0);
            Some((date, attr(tag, "data-level")?.parse().ok()?, n))
        })
        .collect();
    out.sort();
    out
}

/// `"key" "value"` pairs anywhere in a Valve KeyValues file. Quotes and backslashes in them come with a backslash.
pub fn vdf(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut rest = l.chars();
            // The next thing in quotes, as it was meant.
            let mut quoted = || {
                rest.find(|c| *c == '"')?;
                let mut s = String::new();
                loop {
                    match rest.next()? {
                        '"' => return Some(s),
                        '\\' => match rest.next()? {
                            c @ ('"' | '\\') => s.push(c),
                            c => s.extend(['\\', c]),
                        },
                        c => s.push(c),
                    }
                }
            };
            let k = quoted()?;
            let v = quoted()?;
            k.eq_ignore_ascii_case(key).then_some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_addresses() {
        for t in ["https://a.example/B.ics?k=C", "webcal://a.example/B.ics?k=C", "webcals://a.example/B.ics?k=C", "Webcal://a.example/B.ics?k=C", " HTTPS://a.example/B.ics?k=C "] {
            assert_eq!(calendar(t).as_deref(), Some("https://a.example/B.ics?k=C"), "{t}");
        }
        assert_eq!(calendar("https://a.example/?next=webcal://b").as_deref(), Some("https://a.example/?next=webcal://b"));
        for t in ["", "http://a.example/b.ics", "a.example/b.ics", "https://", "webcal:// ", "ftp://a.example"] {
            assert_eq!(calendar(t), None, "{t}");
        }
    }
    #[test]
    fn picks_a_london() {
        let t = towns(
            r#"{"results":[{"name":"London","admin1":"England","country":"United Kingdom","latitude":51.5,"longitude":-0.1,"feature_code":"PPLC","population":8961989},{"name":"London","admin1":"Ontario","country":"Canada","latitude":42.9,"longitude":-81.2,"feature_code":"PPL","population":346765},{"name":"London Bridge","latitude":51.5,"longitude":-0.1,"feature_code":"BDG"}]}"#,
            "lond",
        );
        assert!(sure(&t));
        let t = best(t);
        assert_eq!((t.len(), t[1].region.as_str()), (2, "Ontario, Canada"));
        assert!(towns("{}", "x").is_empty() && towns("x", "").is_empty() && places("{}").is_empty() && places("x").is_empty());
    }
    #[test]
    fn a_district_comes_before_villages_of_that_name() {
        let small = towns(r#"{"results":[{"name":"Yunusemre","admin1":"Giresun","admin2":"Piraziz","country":"Türkiye","latitude":40.9,"longitude":38.1,"feature_code":"PPL"}]}"#, "yunusemre");
        assert!(!sure(&small));
        let more = places(
            r#"{"features":[
            {"properties":{"type":"district","osm_value":"village","name":"Yunusemre","city":"Mihalıççık","state":"Eskişehir","country":"Türkiye"},"geometry":{"coordinates":[31.48,39.70]}},
            {"properties":{"type":"county","osm_value":"county","name":"Yunusemre","state":"Manisa","country":"Türkiye"},"geometry":{"coordinates":[27.30,38.70]}},
            {"properties":{"type":"city","osm_value":"town","name":"Yunusemre","state":"Manisa","country":"Türkiye"},"geometry":{"coordinates":[27.40,38.62]}},
            {"properties":{"type":"city","osm_value":"town","name":""},"geometry":{"coordinates":[]}}]}"#,
        );
        let t = best(small.into_iter().chain(more).collect());
        assert_eq!(t.iter().map(|t| (t.region.as_str(), t.lat)).collect::<Vec<_>>(), [("Manisa, Türkiye", 38.62), ("Piraziz, Giresun, Türkiye", 40.9), ("Mihalıççık, Eskişehir, Türkiye", 39.7)]);
        assert!(sure(&towns(r#"{"results":[{"name":"Şehzadeler","latitude":1,"longitude":1,"feature_code":"PPLA2"}]}"#, "SEHZA")));
    }
    #[test]
    fn a_position_is_only_known_roughly() {
        let t = Town::around(38.614_024, 27.430_305);
        assert_eq!((t.lat, t.lon), (38.61, 27.43));
    }
    #[test]
    fn reads_weather() {
        let w = weather(
            r#"{"current":{"time":"2026-12-24T11:15","temperature_2m":5.1,"apparent_temperature":2.0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1},
          "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00"],"temperature_2m":[4,5,6],"weather_code":[3,61,0],"precipitation_probability":[1,2,3]},
          "daily":{"time":["2026-12-24"],"temperature_2m_min":[1],"temperature_2m_max":[7],"weather_code":[95]}}"#,
        )
        .unwrap();
        assert_eq!((w.sky, w.hours.len(), w.hours[0].0, w.days[0].3), (Sky::Rain, 2, 11, Sky::Storm));
        assert!(weather("{}").is_none());
    }
    #[test]
    fn a_missing_observation_is_not_a_zero_reading() {
        let mut data = serde_json::json!({
            "current": {"time": "2026-12-24T11:15", "weather_code": 0, "temperature_2m": 0, "apparent_temperature": 0, "wind_speed_10m": 0, "relative_humidity_2m": 80},
            "hourly": {"time": []},
            "daily": {"time": []}
        });
        assert_eq!(weather(&data.to_string()).unwrap().temp, 0.0);
        for field in ["temperature_2m", "apparent_temperature", "wind_speed_10m", "relative_humidity_2m"] {
            let old = data["current"][field].take();
            assert!(weather(&data.to_string()).is_none(), "{field}");
            data["current"][field] = old;
        }
    }
    #[test]
    fn reads_github_user() {
        for input in ["ada", "@ada", "https://github.com/ada/", "https://github.com/ada?tab=repositories", "https://github.com/ada/#readme", "https://github.com/ada?tab=repositories&q=org/repo"] {
            assert_eq!(github_user(input), "ada", "{input}");
        }
    }
    #[test]
    fn reads_contributions() {
        let h = r#"<td data-date="2026-12-24" id="d-0-1" data-level="3" role="x"></td><td data-date="2026-12-23" id="d-0-0" data-level="0"></td>
          <tool-tip id="t1" for="d-0-1" x>13 contributions on December 24th.</tool-tip><tool-tip for="d-0-0">No contributions on December 23rd.</tool-tip>"#;
        assert_eq!(contributions(h), [(Date::new(2026, 12, 23), 0, 0), (Date::new(2026, 12, 24), 3, 13)]);
    }
    #[test]
    fn steam_names_may_have_quotes() {
        assert_eq!(vdf(r#""name" "The \"Best\" Game""#, "name"), [r#"The "Best" Game"#]);
        assert_eq!(vdf(r#""path" "D:\\Games""#, "path"), [r"D:\Games"]);
    }
    #[test]
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
}
