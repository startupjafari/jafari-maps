//! A request in plain words answered with a text and a link to the map: for
//! other programs and for chats. Every number is of the data of the server.

use super::Skill;
use super::words::{Lang, Topic, Wish, forms, read};
use crate::App;
use crate::api::sources::blocking;
use crate::api::{geo, time};
use crate::error::{ApiError, ApiResult};
use crate::nano::{Action, TIMEOUT};
use crate::store::{Reader, now};
use geosearch::Hit;
use serde_json::{Value, json};
use std::fmt::Write;
use std::sync::Arc;
use std::time::Duration;

/// Who asks, and what they may see.
pub struct Asker {
    pub org: String,
    pub reader: Reader,
    /// Kinds of requests that are closed.
    pub closed: Vec<Skill>,
}

pub struct Reply {
    /// `None`: it was not understood.
    pub topic: Option<Topic>,
    pub text: String,
    pub place: Option<Hit>,
    pub zoom: f64,
    pub sources: Vec<(String, Option<String>)>,
    /// The model has read the request; the answer is not its own anyway.
    pub model: bool,
}

struct Say {
    unread: &'static str,
    closed: &'static str,
    nothing: &'static str,
    source: &'static str,
    of: &'static str,
}

fn say(l: Lang) -> Say {
    match l {
        Lang::Ru => Say {
            unread: "Не понял просьбу. Спросите о погоде, событиях рядом, расстоянии, маршруте, высоте или назовите место: «Погода в Астане».",
            closed: "Это умение закрыто администратором организации.",
            nothing: "Не нашёл на карте: ",
            source: "Источник: ",
            of: "данные на",
        },
        Lang::Kk => Say {
            unread: "Өтінішті түсінбедім. Ауа райы, жақын оқиғалар, қашықтық, маршрут, биіктік туралы сұраңыз немесе орынды атаңыз: «Астанадағы ауа райы».",
            closed: "Бұл мүмкіндікті ұйым әкімшісі жапқан.",
            nothing: "Картадан табылмады: ",
            source: "Дереккөз: ",
            of: "дерек уақыты",
        },
        Lang::En => Say {
            unread: "I did not understand the request. Ask about weather, events nearby, a distance, a route, an elevation, or name a place: “Weather in Astana”.",
            closed: "The administrator of the organization has closed this skill.",
            nothing: "Not found on the map: ",
            source: "Source: ",
            of: "data of",
        },
    }
}

/// `1234.5` as `1 234,5`; whole numbers have no fraction.
fn num(v: f64, digits: usize, l: Lang) -> String {
    let s = format!("{:.*}", digits, v.abs());
    let (whole, part) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    if v < 0.0 && s.chars().any(|c| ('1'..='9').contains(&c)) {
        out.push('−');
    }
    let grouped = whole.len() > 4 || l == Lang::En;
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) && grouped {
            out.push(if l == Lang::En { ',' } else { '\u{a0}' });
        }
        out.push(c);
    }
    let part = part.trim_end_matches('0');
    if !part.is_empty() {
        out.push(if l == Lang::En { '.' } else { ',' });
        out.push_str(part);
    }
    out
}

fn km(l: Lang) -> &'static str {
    if l == Lang::En { "km" } else { "км" }
}

fn same(a: &str, b: &str) -> bool {
    let fold = |s: &str| s.to_lowercase().replace('ё', "е");
    fold(a) == fold(b)
}

/// The search always finds something; a name has to begin as was said.
fn speaks_of(h: &Hit, form: &str) -> bool {
    let known = format!("{} {}", h.name, h.address).to_lowercase();
    let first = form.split([' ', '-']).next().unwrap_or_default();
    let stem: String = first.to_lowercase().chars().take(4).collect();
    let mut words = known.split(|c: char| !c.is_alphanumeric());
    stem.chars().count() > 2 && words.any(|w| w.starts_with(&stem))
}

/// The place by its name in any case; `None`: only something else was found.
async fn find(app: &Arc<App>, name: &str, l: Lang) -> ApiResult<Option<Hit>> {
    if let Some(w) = geosearch::parse_coordinates(name) {
        let (lon, lat) = (w.at.lon_deg(), w.at.lat_deg());
        return Ok(Some(Hit {
            id: "o0".into(),
            class: "coordinate".into(),
            name: format!("{lat:.4}, {lon:.4}"),
            address: String::new(),
            position: [lon, lat],
            bbox: None,
            distance: None,
            score: 1.0,
            source: None,
        }));
    }
    let mut near = None;
    for form in forms(name, l) {
        let hits = geo::find(app, &form, l.code(), 5).await?;
        if let Some(h) = hits.iter().find(|h| same(&h.name, &form)) {
            return Ok(Some(h.clone()));
        }
        // "Abay 10, Almaty" is called otherwise on the map.
        if near.is_none() && form.contains([' ', '-']) {
            near = hits.into_iter().find(|h| speaks_of(h, &form));
        }
    }
    Ok(near)
}

/// What the model makes of words that the rules do not know.
async fn think(app: &Arc<App>, text: &str) -> Option<Wish> {
    app.nano.as_ref()?;
    let wait = tokio::time::timeout(Duration::from_secs(4), app.nano_permits.acquire());
    let _permit = wait.await.ok()?.ok()?;
    let text = text.to_owned();
    let plan = blocking(app, move |app| {
        let nano = app.nano.as_ref().ok_or_else(ApiError::not_found)?;
        let plan = match nano.known(&text, None) {
            Some(p) => p,
            None => nano
                .learn(&text, None, TIMEOUT)
                .map_err(ApiError::internal)?,
        };
        Ok(plan)
    });
    let plan = plan.await.ok()??;
    let topic = match (plan.ask, plan.topic, plan.action) {
        (Some("far"), ..) => Topic::Distance,
        (Some("height"), ..) => Topic::Height,
        (Some("risk"), ..) => Topic::Danger,
        (_, _, Action::Route) => Topic::Route,
        (_, Some("quakes"), _) => Topic::Quakes,
        (_, Some("fires"), _) => Topic::Fires,
        (_, Some("weather" | "temperature" | "rain" | "wind"), _) => Topic::Weather,
        (None, None, Action::Fly | Action::Show) => Topic::Place,
        // Something the page can show and a text can not.
        _ => return None,
    };
    (!plan.places.is_empty()).then_some(Wish {
        topic,
        places: plan.places,
    })
}

pub async fn reply(app: &Arc<App>, who: &Asker, text: &str, l: Lang) -> ApiResult<Reply> {
    let words = say(l);
    let mut out = Reply {
        topic: None,
        text: words.unread.to_owned(),
        place: None,
        zoom: 9.0,
        sources: Vec::new(),
        model: false,
    };
    if !text.chars().any(char::is_alphanumeric) {
        return Ok(out);
    }
    let mut wish = read(text, l);
    let mut found = Vec::new();
    for first in [true, false] {
        found.clear();
        if let Some(w) = &wish {
            for p in w.places.iter().take(2) {
                found.push(find(app, p, l).await?);
            }
        }
        if wish.is_some() && found.iter().all(Option::is_some) {
            break;
        }
        // Whole sentences are for the model, when there is one.
        if first
            && !who.closed.contains(&Skill::Model)
            && let Some(w) = think(app, text).await
        {
            (wish, out.model) = (Some(w), true);
        } else {
            break;
        }
    }
    let Some(wish) = wish else {
        return Ok(out);
    };
    if let Some(i) = found.iter().position(Option::is_none) {
        // Without a word of what is asked it was no name at all.
        if matches!(wish.topic, Topic::Place) {
            return Ok(out);
        }
        out.text = format!("{}{}.", words.nothing, wish.places[i]);
        return Ok(out);
    }
    let mut found: Vec<Hit> = found.into_iter().flatten().collect();
    let need = match wish.topic {
        Topic::Quakes | Topic::Fires | Topic::Danger => Some(Skill::Events),
        Topic::Route => Some(Skill::Routes),
        _ => None,
    };
    if need.is_some_and(|s| who.closed.contains(&s)) {
        out.topic = Some(wish.topic);
        out.text = words.closed.to_owned();
        return Ok(out);
    }
    let two = found.len() > 1;
    out.topic = Some(match wish.topic {
        Topic::Route | Topic::Distance if !two => Topic::Place,
        t => t,
    });
    match out.topic {
        Some(Topic::Route) => route(app, &found, l, &mut out).await?,
        Some(Topic::Distance) => distance(&found, l, &mut out),
        Some(Topic::Height) => height(app, &found[0], l, &mut out).await?,
        Some(t @ (Topic::Weather | Topic::Quakes | Topic::Fires | Topic::Danger)) => {
            around(app, who, &found[0], t, l, &mut out).await?;
        }
        _ => {
            let h = &found[0];
            let [lon, lat] = h.position;
            out.text = h.name.clone();
            if !h.address.is_empty() && !same(&h.address, &h.name) {
                let _ = write!(out.text, ", {}", h.address);
            }
            let _ = write!(out.text, ". {lat:.5}, {lon:.5}.");
            out.sources
                .push(("© OpenStreetMap contributors".into(), None));
            out.zoom = 11.0;
        }
    }
    out.place = Some(found.swap_remove(0));
    if !out.sources.is_empty() {
        let list = out.sources.iter().map(|(name, at)| match at {
            Some(at) => format!("{name}, {} {at}", words.of),
            None => name.clone(),
        });
        let list = list.collect::<Vec<_>>().join("; ");
        let _ = write!(out.text, "\n{}{list}.", words.source);
    }
    Ok(out)
}

fn ends(found: &[Hit]) -> String {
    format!("{} — {}", found[0].name, found[1].name)
}

fn distance(found: &[Hit], l: Lang, out: &mut Reply) {
    let at = |h: &Hit| geocore::Coord::from_degrees(h.position[0], h.position[1]);
    let d = geocore::geodesy::distance(at(&found[0]), at(&found[1])) / 1000.0;
    let digits = usize::from(d < 100.0);
    let how = match l {
        Lang::Ru => "по прямой",
        Lang::Kk => "түзу сызықпен",
        Lang::En => "in a straight line",
    };
    out.text = format!("{}: {} {} {how}.", ends(found), num(d, digits, l), km(l));
    out.sources
        .push(("© OpenStreetMap contributors".into(), None));
    out.zoom = 5.0;
}

async fn route(app: &Arc<App>, found: &[Hit], l: Lang, out: &mut Reply) -> ApiResult<()> {
    let points = [found[0].position, found[1].position];
    let (metres, seconds) = match geo::way(app, points, l.code()).await {
        Ok(w) => w,
        Err(e) if e.status.is_client_error() => {
            distance(found, l, out);
            let no = match l {
                Lang::Ru => "Маршрута по дорогам не нашёл. ",
                Lang::Kk => "Жолмен маршрут табылмады. ",
                Lang::En => "No way by road was found. ",
            };
            out.text.insert_str(0, no);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let minutes = (seconds / 60.0).round() as u64;
    let (h, m) = (minutes / 60, minutes % 60);
    let took = match (l, h) {
        (Lang::En, 0) => format!("{m} min"),
        (Lang::En, _) => format!("{h} h {m} min"),
        (Lang::Ru, 0) => format!("{m} мин"),
        (Lang::Ru, _) => format!("{h} ч {m} мин"),
        (Lang::Kk, 0) => format!("{m} мин"),
        (Lang::Kk, _) => format!("{h} сағ {m} мин"),
    };
    let free = match l {
        Lang::Ru => "на машине, без учёта пробок",
        Lang::Kk => "көлікпен, кептеліс ескерілмеген",
        Lang::En => "by car, traffic is not counted",
    };
    let way = num(metres / 1000.0, usize::from(metres < 100_000.0), l);
    out.text = format!("{}: {way} {}, {took} ({free}).", ends(found), km(l));
    out.sources
        .push(("© OpenStreetMap contributors".into(), None));
    out.zoom = 6.0;
    Ok(())
}

async fn height(app: &Arc<App>, at: &Hit, l: Lang, out: &mut Reply) -> ApiResult<()> {
    let h = geo::height(app, at.position).await?;
    out.text = match (h, l) {
        (Some(h), Lang::Ru) => format!(
            "{}: {} м над уровнем моря по модели рельефа. Острые вершины она сглаживает, настоящая высота больше.",
            at.name,
            num(h, 0, l)
        ),
        (Some(h), Lang::Kk) => format!(
            "{}: бедер моделі бойынша теңіз деңгейінен {} м. Модель үшкір шыңдарды тегістейді, нақты биіктік одан жоғары.",
            at.name,
            num(h, 0, l)
        ),
        (Some(h), Lang::En) => format!(
            "{}: {} m above sea level by the relief model. It smooths sharp summits, which are higher.",
            at.name,
            num(h, 0, l)
        ),
        (None, Lang::Ru) => format!("{}: высота неизвестна, рельефа здесь нет.", at.name),
        (None, Lang::Kk) => format!("{}: биіктігі белгісіз, мұнда бедер жоқ.", at.name),
        (None, Lang::En) => format!(
            "{}: the elevation is not known, there is no relief here.",
            at.name
        ),
    };
    if h.is_some() {
        out.sources
            .push(("Copernicus DEM © DLR, Airbus".into(), None));
    }
    out.zoom = 11.0;
    Ok(())
}

/// Weather of the day or events near a place, as in the brief of the morning.
async fn around(
    app: &Arc<App>,
    who: &Asker,
    at: &Hit,
    topic: Topic,
    l: Lang,
    out: &mut Reply,
) -> ApiResult<()> {
    let (org, reader) = (who.org.clone(), who.reader.clone());
    let (name, position) = (at.name.clone(), at.position);
    let v = blocking(app, move |app| {
        app.around_point(&org, &reader, &name, position, now())
            .map_err(ApiError::internal)
    })
    .await?;
    out.text = if topic == Topic::Weather {
        weather(&v["weather"], &at.name, l, &mut out.sources)
    } else {
        events(&v["events"], &at.name, topic, l, &mut out.sources)
    };
    out.zoom = if topic == Topic::Weather { 8.0 } else { 7.0 };
    Ok(())
}

/// To the minute, UTC: a chat does not know the clock of the reader.
fn minute(v: &Value) -> Option<String> {
    let t: jiff::Timestamp = v.as_str()?.parse().ok()?;
    Some(time(t.as_second()).get(..16)?.replace('T', " ") + " UTC")
}

fn weather(w: &Value, name: &str, l: Lang, sources: &mut Vec<(String, Option<String>)>) -> String {
    let o = &w["cells"][0]["outlook"];
    let (Some(min), Some(max)) = (o["min"].as_f64(), o["max"].as_f64()) else {
        return match l {
            Lang::Ru => format!("{name}: прогноза на этом сервере сейчас нет."),
            Lang::Kk => format!("{name}: бұл серверде қазір болжам жоқ."),
            Lang::En => format!("{name}: this server has no forecast now."),
        };
    };
    let v = |k: &str| o[k].as_f64().unwrap_or(0.0);
    let (a, b) = (num(min, 0, l), num(max, 0, l));
    let gusts = num(v("gusts"), 0, l);
    let (rain, snow) = (v("rain"), v("snow"));
    let mostly_snow = snow * 2.0 > rain;
    let fallen = num(rain, 1, l);
    let mut s = match l {
        Lang::Ru => {
            format!("{name}, ближайшие сутки: от {a} до {b} °C, порывы ветра до {gusts} м/с")
        }
        Lang::Kk => format!("{name}, алдағы тәулік: {a} – {b} °C, екпінді жел {gusts} м/с дейін"),
        Lang::En => format!("{name}, the next 24 hours: {a} to {b} °C, gusts up to {gusts} m/s"),
    };
    s.push_str(&match (l, rain >= 0.1, mostly_snow) {
        (Lang::Ru, false, _) => ", без осадков".into(),
        (Lang::Kk, false, _) => ", жауын-шашынсыз".into(),
        (Lang::En, false, _) => ", no precipitation".into(),
        (Lang::Ru, _, true) => format!(", снег, {fallen} мм воды"),
        (Lang::Ru, ..) => format!(", дождь {fallen} мм"),
        (Lang::Kk, _, true) => format!(", қар, {fallen} мм су"),
        (Lang::Kk, ..) => format!(", жаңбыр {fallen} мм"),
        (Lang::En, _, true) => format!(", snow, {fallen} mm of water"),
        (Lang::En, ..) => format!(", rain {fallen} mm"),
    });
    s.push('.');
    if let Some(a) = w["attribution"].as_str() {
        sources.push((a.to_owned(), minute(&w["fetched"])));
    }
    s
}

fn kind_name(kind: &str, l: Lang) -> &str {
    match (kind, l) {
        ("earthquake", Lang::Ru) => "землетрясения",
        ("earthquake", Lang::Kk) => "жер сілкінісі",
        ("earthquake", Lang::En) => "earthquakes",
        ("fire", Lang::Ru) => "пожары и тепловые аномалии",
        ("fire", Lang::Kk) => "өрттер мен жылу ауытқулары",
        ("fire", Lang::En) => "fires and thermal anomalies",
        ("volcano", Lang::Ru) => "извержения вулканов",
        ("volcano", Lang::Kk) => "жанартау атқылауы",
        ("volcano", Lang::En) => "volcanic eruptions",
        ("storm", Lang::Ru) => "ураганы",
        ("storm", Lang::Kk) => "дауылдар",
        ("storm", Lang::En) => "storms",
        ("air", Lang::Ru) => "грязный воздух",
        ("air", Lang::Kk) => "лас ауа",
        ("air", Lang::En) => "polluted air",
        _ => kind,
    }
}

fn events(
    all: &Value,
    name: &str,
    topic: Topic,
    l: Lang,
    sources: &mut Vec<(String, Option<String>)>,
) -> String {
    let wanted = |k: &str| match topic {
        Topic::Quakes => k == "earthquake",
        Topic::Fires => k == "fire",
        _ => true,
    };
    let mut lines = Vec::new();
    for e in all.as_array().into_iter().flatten() {
        let kind = e["kind"].as_str().unwrap_or_default();
        if !wanted(kind) {
            continue;
        }
        let (radius, days) = (
            num(e["radius_km"].as_f64().unwrap_or(0.0), 0, l),
            e["days"].as_i64().unwrap_or(1),
        );
        let hit = &e["hits"][0];
        let n = hit["events"].as_u64().unwrap_or(0);
        let what = kind_name(kind, l);
        let within = match l {
            Lang::Ru => format!("до {radius} км, за {days} сут."),
            Lang::Kk => format!("{radius} км дейін, {days} тәулік"),
            Lang::En => format!("within {radius} km, {days} d"),
        };
        let mut line = format!("• {what} ({within}): ");
        if n == 0 {
            line.push_str(match l {
                Lang::Ru => "не замечены",
                Lang::Kk => "байқалмаған",
                Lang::En => "none seen",
            });
        } else {
            let far = num(hit["km"].as_f64().unwrap_or(0.0), 0, l);
            let names = &hit["event"]["names"];
            let title = [l.code(), "en", "ru", "und"]
                .iter()
                .find_map(|c| names[*c].as_str())
                .unwrap_or_default();
            let most = match l {
                Lang::Ru => "сильнейшее",
                Lang::Kk => "ең күштісі",
                Lang::En => "the strongest",
            };
            let _ = write!(line, "{n}; {most}: {title}, {far} {}", km(l));
        }
        lines.push(line);
        for s in e["sources"].as_array().into_iter().flatten() {
            let by = s["attribution"].as_str().unwrap_or_default().to_owned();
            if !sources.iter().any(|x| x.0 == by) {
                sources.push((by, minute(&s["fetched"])));
            }
        }
    }
    if lines.is_empty() {
        return match l {
            Lang::Ru => format!("{name}: таких данных на этом сервере нет, поэтому неизвестно."),
            Lang::Kk => format!("{name}: бұл серверде мұндай дерек жоқ, сондықтан белгісіз."),
            Lang::En => format!("{name}: this server has no such data, so it is not known."),
        };
    }
    format!("{name}\n{}", lines.join("\n"))
}

impl Reply {
    /// Where it is seen on the map. Without the public address of the server
    /// it is a path: nobody else knows how the server is reached.
    pub fn link(&self, app: &App, text: &str) -> String {
        let base = app.config.public_url.as_deref().unwrap_or_default();
        let base = base.trim_end_matches('/');
        let mut hash = Vec::new();
        if let Some(h) = &self.place {
            let [lon, lat] = h.position;
            hash.push(format!("at={lat:.4},{lon:.4},{}", self.zoom));
        }
        if self.topic.is_some() {
            let mut q = String::new();
            for b in text.bytes() {
                if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                    q.push(char::from(b));
                } else {
                    let _ = write!(q, "%{b:02X}");
                }
            }
            hash.push(format!("ask={q}"));
        }
        format!("{base}/#{}", hash.join("&"))
    }

    pub fn json(&self, app: &App, text: &str, l: Lang) -> Value {
        let place = self
            .place
            .as_ref()
            .map(|h| json!({"name": h.name, "position": h.position}));
        let sources = self.sources.iter();
        json!({
            "understood": self.topic.is_some(), "topic": self.topic, "lang": l.code(),
            "text": self.text, "link": self.link(app, text), "place": place, "model": self.model,
            "sources": sources.map(|(n, at)| json!({"name": n, "at": at})).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_people_do() {
        assert_eq!(num(1234.0, 0, Lang::Ru), "1234");
        assert_eq!(num(12345.5, 1, Lang::Ru), "12\u{a0}345,5");
        assert_eq!(num(1234.0, 1, Lang::En), "1,234");
        assert_eq!(num(-0.4, 0, Lang::Ru), "0");
        assert_eq!(num(-12.0, 0, Lang::Ru), "−12");
    }
}
