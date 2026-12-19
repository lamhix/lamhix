//! Prayer times, the Qibla and the Hijri date, worked out locally (no network).
//!
//! `prayer` / `مواعيد الصلاة` lists today's times with the next one marked, `qibla` /
//! `القبلة` gives the direction, `hijri` / `هجري` today's Hijri date. The location comes
//! from settings, or is guessed from the system time zone.
//!
//! Sun position after the formulas popularised by praytimes.org (accurate to a minute or
//! so); the Hijri date is the arithmetic (tabular) calendar, which can differ from the
//! announced one by a day.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

/// `[prayer]` in settings.toml. Everything optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrayerSettings {
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Shown in results, e.g. "Amman".
    pub city: Option<String>,
    /// jordan, makkah, egypt, isna, mwl, karachi. Default: by time zone.
    pub method: Option<String>,
    /// "hanafi" for the later Asr; default the majority (shafi) one.
    pub asr: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Method {
    name: &'static str,
    fajr: f64,
    isha: Isha,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Isha {
    Angle(f64),
    /// Minutes after Maghrib (Umm al-Qura).
    Minutes(f64),
}

const METHODS: &[(&str, Method)] = &[
    (
        "mwl",
        Method {
            name: "Muslim World League",
            fajr: 18.,
            isha: Isha::Angle(17.),
        },
    ),
    (
        "jordan",
        Method {
            name: "Jordan",
            fajr: 18.,
            isha: Isha::Angle(18.),
        },
    ),
    (
        "makkah",
        Method {
            name: "Umm al-Qura",
            fajr: 18.5,
            isha: Isha::Minutes(90.),
        },
    ),
    (
        "egypt",
        Method {
            name: "Egyptian Authority",
            fajr: 19.5,
            isha: Isha::Angle(17.5),
        },
    ),
    (
        "isna",
        Method {
            name: "ISNA",
            fajr: 15.,
            isha: Isha::Angle(15.),
        },
    ),
    (
        "karachi",
        Method {
            name: "Karachi",
            fajr: 18.,
            isha: Isha::Angle(18.),
        },
    ),
];

/// Time zone to a city in it, for guessing the location.
const ZONES: &[(&str, &str, f64, f64)] = &[
    ("Asia/Amman", "Amman", 31.9539, 35.9106),
    ("Asia/Riyadh", "Riyadh", 24.7136, 46.6753),
    ("Asia/Dubai", "Dubai", 25.2048, 55.2708),
    ("Asia/Qatar", "Doha", 25.2854, 51.5310),
    ("Asia/Kuwait", "Kuwait City", 29.3759, 47.9774),
    ("Asia/Bahrain", "Manama", 26.2285, 50.5860),
    ("Asia/Muscat", "Muscat", 23.5880, 58.3829),
    ("Asia/Baghdad", "Baghdad", 33.3152, 44.3661),
    ("Asia/Damascus", "Damascus", 33.5138, 36.2765),
    ("Asia/Beirut", "Beirut", 33.8938, 35.5018),
    ("Asia/Hebron", "Jerusalem", 31.7683, 35.2137),
    ("Asia/Gaza", "Gaza", 31.5017, 34.4668),
    ("Asia/Jerusalem", "Jerusalem", 31.7683, 35.2137),
    ("Asia/Aden", "Sanaa", 15.3694, 44.1910),
    ("Africa/Cairo", "Cairo", 30.0444, 31.2357),
    ("Africa/Khartoum", "Khartoum", 15.5007, 32.5599),
    ("Africa/Tripoli", "Tripoli", 32.8872, 13.1913),
    ("Africa/Tunis", "Tunis", 36.8065, 10.1815),
    ("Africa/Algiers", "Algiers", 36.7538, 3.0588),
    ("Africa/Casablanca", "Casablanca", 33.5731, -7.5898),
    ("Europe/Istanbul", "Istanbul", 41.0082, 28.9784),
    ("Asia/Karachi", "Karachi", 24.8607, 67.0011),
    ("Asia/Kolkata", "Delhi", 28.6139, 77.2090),
    ("Asia/Jakarta", "Jakarta", -6.2088, 106.8456),
    ("Asia/Kuala_Lumpur", "Kuala Lumpur", 3.1390, 101.6869),
    ("Europe/London", "London", 51.5074, -0.1278),
    ("Europe/Paris", "Paris", 48.8566, 2.3522),
    ("Europe/Berlin", "Berlin", 52.5200, 13.4050),
    ("America/New_York", "New York", 40.7128, -74.0060),
    ("America/Chicago", "Chicago", 41.8781, -87.6298),
    ("America/Los_Angeles", "Los Angeles", 34.0522, -118.2437),
    ("America/Toronto", "Toronto", 43.6532, -79.3832),
    ("Australia/Sydney", "Sydney", -33.8688, 151.2093),
];

const KAABA: (f64, f64) = (21.4225, 39.8262);

/// Cities the settings screen offers, without repeats, in table order.
pub fn cities() -> Vec<&'static str> {
    let mut seen = Vec::new();
    for (_, city, ..) in ZONES {
        if !seen.contains(city) {
            seen.push(*city);
        }
    }
    seen
}

/// Calculation methods: (key for settings.toml, name).
pub fn methods() -> Vec<(&'static str, &'static str)> {
    METHODS.iter().map(|(key, m)| (*key, m.name)).collect()
}

struct Place {
    latitude: f64,
    longitude: f64,
    city: String,
    method: Method,
    hanafi: bool,
}

fn place(settings: &PrayerSettings) -> Option<Place> {
    let zone = TimeZone::system()
        .iana_name()
        .map(str::to_string)
        .unwrap_or_default();
    let guess = ZONES.iter().find(|(name, ..)| *name == zone);
    // A city from the list brings its own location (the settings screen picks one).
    let listed = settings.city.as_deref().and_then(|name| {
        ZONES
            .iter()
            .find(|(_, city, ..)| city.eq_ignore_ascii_case(name))
    });
    let (latitude, longitude, city) = match (settings.latitude, settings.longitude) {
        (Some(lat), Some(lng)) => (lat, lng, settings.city.clone().unwrap_or_default()),
        _ if listed.is_some() => {
            let (_, city, lat, lng) = listed.expect("checked");
            (*lat, *lng, city.to_string())
        }
        _ => {
            let (_, city, lat, lng) = guess?;
            (
                *lat,
                *lng,
                settings.city.clone().unwrap_or_else(|| city.to_string()),
            )
        }
    };
    let method_key = settings.method.clone().unwrap_or_else(|| {
        match zone.as_str() {
            "Asia/Amman" => "jordan",
            "Asia/Riyadh" | "Asia/Aden" => "makkah",
            "Africa/Cairo" | "Africa/Khartoum" | "Asia/Damascus" | "Asia/Beirut"
            | "Asia/Baghdad" => "egypt",
            z if z.starts_with("America/") => "isna",
            "Asia/Karachi" | "Asia/Kolkata" => "karachi",
            _ => "mwl",
        }
        .to_string()
    });
    let method = METHODS
        .iter()
        .find(|(key, _)| *key == method_key.to_lowercase())
        .map_or(METHODS[0].1, |(_, m)| *m);
    let hanafi = settings
        .asr
        .as_deref()
        .is_some_and(|a| a.eq_ignore_ascii_case("hanafi"));
    Some(Place {
        latitude,
        longitude,
        city,
        method,
        hanafi,
    })
}

// ---- sun -----------------------------------------------------------------------------

fn sin(d: f64) -> f64 {
    d.to_radians().sin()
}
fn cos(d: f64) -> f64 {
    d.to_radians().cos()
}
fn tan(d: f64) -> f64 {
    d.to_radians().tan()
}
fn arcsin(x: f64) -> f64 {
    x.asin().to_degrees()
}
fn arccos(x: f64) -> f64 {
    x.acos().to_degrees()
}
fn arccot(x: f64) -> f64 {
    (1. / x).atan().to_degrees()
}
fn arctan2(y: f64, x: f64) -> f64 {
    y.atan2(x).to_degrees()
}

/// Declination and equation of time (hours) at Julian day `jd`.
fn sun_position(jd: f64) -> (f64, f64) {
    let d = jd - 2451545.0;
    let g = (357.529 + 0.98560028 * d).rem_euclid(360.);
    let q = (280.459 + 0.98564736 * d).rem_euclid(360.);
    let l = (q + 1.915 * sin(g) + 0.020 * sin(2. * g)).rem_euclid(360.);
    let e = 23.439 - 0.00000036 * d;
    let ra = (arctan2(cos(e) * sin(l), cos(l)) / 15.).rem_euclid(24.);
    let eqt = q / 15. - ra;
    let decl = arcsin(sin(e) * sin(l));
    (decl, eqt)
}

fn julian_day(date: Date) -> f64 {
    let (mut y, mut m) = (date.year() as f64, date.month() as f64);
    let d = date.day() as f64;
    if m <= 2. {
        y -= 1.;
        m += 12.;
    }
    let a = (y / 100.).floor();
    let b = 2. - a + (a / 4.).floor();
    (365.25 * (y + 4716.)).floor() + (30.6001 * (m + 1.)).floor() + d + b - 1524.5
}

/// Today's times as hours in UTC: Fajr, Sunrise, Dhuhr, Asr, Maghrib, Isha.
fn times_utc(date: Date, place: &Place) -> Option<[f64; 6]> {
    let jd = julian_day(date) - place.longitude / (15. * 24.);
    let lat = place.latitude;
    let mid_day = |t: f64| {
        let (_, eqt) = sun_position(jd + t);
        (12. - eqt).rem_euclid(24.)
    };
    let sun_angle_time = |angle: f64, t: f64, before_noon: bool| -> Option<f64> {
        let (decl, _) = sun_position(jd + t);
        let noon = mid_day(t);
        let cos_h = (-sin(angle) - sin(decl) * sin(lat)) / (cos(decl) * cos(lat));
        if !(-1.0..=1.0).contains(&cos_h) {
            return None;
        }
        let h = arccos(cos_h) / 15.;
        Some(if before_noon { noon - h } else { noon + h })
    };
    let fajr = sun_angle_time(place.method.fajr, 5. / 24., true)?;
    let sunrise = sun_angle_time(0.833, 6. / 24., true)?;
    let dhuhr = mid_day(12. / 24.);
    let asr = {
        let (decl, _) = sun_position(jd + 13. / 24.);
        let factor = if place.hanafi { 2. } else { 1. };
        let angle = -arccot(factor + tan((lat - decl).abs()));
        sun_angle_time(angle, 13. / 24., false)?
    };
    let maghrib = sun_angle_time(0.833, 18. / 24., false)?;
    let isha = match place.method.isha {
        Isha::Angle(angle) => sun_angle_time(angle, 18. / 24., false)?,
        Isha::Minutes(minutes) => maghrib + minutes / 60.,
    };
    let to_utc = |t: f64| t - place.longitude / 15.;
    Some([fajr, sunrise, dhuhr, asr, maghrib, isha].map(to_utc))
}

fn at(date: Date, utc_hours: f64) -> Option<Zoned> {
    let midnight = date.to_zoned(TimeZone::UTC).ok()?.timestamp();
    let seconds = (utc_hours * 3600.).round() as i64;
    let stamp = Timestamp::from_second(midnight.as_second() + seconds).ok()?;
    Some(stamp.to_zoned(TimeZone::system()))
}

const NAMES: [(&str, &str); 6] = [
    ("Fajr", "الفجر"),
    ("Sunrise", "الشروق"),
    ("Dhuhr", "الظهر"),
    ("Asr", "العصر"),
    ("Maghrib", "المغرب"),
    ("Isha", "العشاء"),
];

fn prayer_items(settings: &PrayerSettings) -> Vec<Item> {
    let Some(place) = place(settings) else {
        return vec![
            Item::new(
                "prayer:setup",
                "Set your location for prayer times",
                Action::Run(crate::commands::Command::OpenSettings(Some(
                    crate::extensions::PRAYER,
                ))),
            )
            .subtitle("Add latitude and longitude under [prayer] in settings")
            .kind("Prayer")
            .glyph(Glyph::Text("🕌".into())),
        ];
    };
    let now = Zoned::now();
    let Some(times) = times_utc(now.date(), &place) else {
        return Vec::new();
    };
    let times: Vec<Zoned> = times.iter().filter_map(|&t| at(now.date(), t)).collect();
    let next = times.iter().position(|t| t.timestamp() > now.timestamp());
    let where_ = if place.city.is_empty() {
        place.method.name.to_string()
    } else {
        format!("{}, {}", place.city, place.method.name)
    };
    times
        .iter()
        .zip(NAMES)
        .enumerate()
        .map(|(i, (time, (english, arabic)))| {
            let clock = time.strftime("%H:%M").to_string();
            let mut subtitle = format!("{arabic} · {where_}");
            if Some(i) == next {
                let left = (time.timestamp().as_second() - now.timestamp().as_second()) / 60;
                subtitle = format!("Next, in {}h {}m · {subtitle}", left / 60, left % 60);
            }
            Item::new(
                format!("prayer:{english}"),
                format!("{english}  {clock}"),
                Action::Copy(clock),
            )
            .subtitle(subtitle)
            .kind("Prayer")
            .glyph(Glyph::Text(if Some(i) == next { "🕌" } else { "◷" }.into()))
        })
        .collect()
}

fn qibla_item(settings: &PrayerSettings) -> Option<Item> {
    let place = place(settings)?;
    let (lat, lng) = (place.latitude, place.longitude);
    let bearing = arctan2(
        sin(KAABA.1 - lng),
        cos(lat) * tan(KAABA.0) - sin(lat) * cos(KAABA.1 - lng),
    )
    .rem_euclid(360.);
    const POINTS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let point = POINTS[((bearing + 22.5) / 45.) as usize % 8];
    let text = format!("{bearing:.0}° {point}");
    Some(
        Item::new("prayer:qibla", format!("Qibla  {text}"), Action::Copy(text))
            .subtitle(format!(
                "From true north, from {}",
                if place.city.is_empty() {
                    "your location"
                } else {
                    &place.city
                }
            ))
            .kind("Prayer")
            .glyph(Glyph::Text("🧭".into())),
    )
}

// ---- Hijri ---------------------------------------------------------------------------

const HIJRI_MONTHS: [&str; 12] = [
    "محرم",
    "صفر",
    "ربيع الأول",
    "ربيع الآخر",
    "جمادى الأولى",
    "جمادى الآخرة",
    "رجب",
    "شعبان",
    "رمضان",
    "شوال",
    "ذو القعدة",
    "ذو الحجة",
];

/// Gregorian to the arithmetic Hijri calendar: (year, month 1-12, day).
pub fn to_hijri(date: Date) -> (i64, i64, i64) {
    let (y, m, d) = (date.year() as i64, date.month() as i64, date.day() as i64);
    let a = (14 - m) / 12;
    let y2 = y + 4800 - a;
    let m2 = m + 12 * a - 3;
    let jdn = d + (153 * m2 + 2) / 5 + 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 - 32045;
    let mut l = jdn - 1948440 + 10632;
    let n = (l - 1) / 10631;
    l = l - 10631 * n + 354;
    let j = ((10985 - l) / 5316) * ((50 * l) / 17719) + (l / 5670) * ((43 * l) / 15238);
    l = l - ((30 - j) / 15) * ((17719 * j) / 50) - (j / 16) * ((15238 * j) / 43) + 29;
    let month = (24 * l) / 709;
    let day = l - (709 * month) / 24;
    let year = 30 * n + j - 30;
    (year, month, day)
}

fn hijri_item(date: Date) -> Item {
    let (year, month, day) = to_hijri(date);
    let text = format!(
        "{day} {} {year} هـ",
        HIJRI_MONTHS[(month - 1).clamp(0, 11) as usize]
    );
    Item::new("prayer:hijri", text.clone(), Action::Copy(text))
        .subtitle(format!(
            "Hijri date of {date} (arithmetic calendar, may differ by a day)"
        ))
        .kind("Hijri")
        .glyph(Glyph::Text("☪".into()))
}

/// Rows for prayer, Qibla and Hijri questions.
pub fn answers(query: &str, settings: &PrayerSettings) -> Vec<Item> {
    let q = crate::layouts::normalize_arabic(&query.trim().to_lowercase());
    let q = q.as_str();
    const PRAYER: &[&str] = &[
        "prayer",
        "prayers",
        "prayer times",
        "salah",
        "salat",
        "namaz",
        "athan",
        "adhan",
        "صلاه",
        "الصلاه",
        "مواعيد الصلاه",
        "اوقات الصلاه",
        "اذان",
        "الاذان",
        "الفجر",
        "الظهر",
        "العصر",
        "المغرب",
        "العشاء",
        "fajr",
        "dhuhr",
        "asr",
        "maghrib",
        "isha",
    ];
    if PRAYER.contains(&q) {
        return prayer_items(settings);
    }
    if matches!(q, "qibla" | "qiblah" | "قبله" | "القبله" | "اتجاه القبله") {
        return qibla_item(settings).into_iter().collect();
    }
    if matches!(q, "hijri" | "هجري" | "التاريخ الهجري" | "الهجري") {
        return vec![hijri_item(Zoned::now().date())];
    }
    if let Some(date) = q
        .strip_prefix("hijri ")
        .or_else(|| q.strip_prefix("هجري "))
        .and_then(|d| d.trim().parse::<Date>().ok())
    {
        return vec![hijri_item(date)];
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn amman() -> Place {
        Place {
            latitude: 31.9539,
            longitude: 35.9106,
            city: "Amman".into(),
            method: METHODS[1].1,
            hanafi: false,
        }
    }

    fn hm(hours: f64, offset: f64) -> String {
        let t = (hours + offset).rem_euclid(24.);
        let minutes = (t * 60.).round() as i64;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    }

    #[test]
    fn amman_times_match_published_ones_within_a_few_minutes() {
        // 2024-06-21, UTC+3. Published (Jordan): Fajr 03:47, Sunrise 05:31, Dhuhr 12:38,
        // Asr 16:18, Maghrib 19:45, Isha 21:24.
        let times = times_utc(date(2024, 6, 21), &amman()).unwrap();
        let expected = ["03:47", "05:31", "12:38", "16:18", "19:45", "21:24"];
        for (got, want) in times.iter().zip(expected) {
            let got = hm(*got, 3.);
            let minutes = |s: &str| {
                let (h, m) = s.split_once(':').unwrap();
                h.parse::<i64>().unwrap() * 60 + m.parse::<i64>().unwrap()
            };
            assert!(
                (minutes(&got) - minutes(want)).abs() <= 4,
                "got {got}, published {want}"
            );
        }
    }

    #[test]
    fn hijri_dates() {
        // 1 Muharram 1446 was announced for 2024-07-07; the arithmetic calendar has it a
        // day later, as its notice says.
        assert_eq!(to_hijri(date(2024, 7, 8)), (1446, 1, 1));
        assert_eq!(to_hijri(date(2025, 3, 1)), (1446, 9, 1));
        // 1 Ramadan 1445 = 2024-03-11.
        assert_eq!(to_hijri(date(2024, 3, 11)), (1445, 9, 1));
    }

    #[test]
    fn qibla_from_amman_points_south_east() {
        let settings = PrayerSettings {
            latitude: Some(31.9539),
            longitude: Some(35.9106),
            ..Default::default()
        };
        let item = qibla_item(&settings).unwrap();
        // About 157° from Amman.
        assert!(
            item.title.contains("15") || item.title.contains("16"),
            "{}",
            item.title
        );
        assert!(item.title.contains("SE") || item.title.contains(" S"));
    }

    #[test]
    fn answers_only_prayer_questions() {
        let settings = PrayerSettings {
            latitude: Some(31.9539),
            longitude: Some(35.9106),
            ..Default::default()
        };
        assert_eq!(answers("prayer", &settings).len(), 6);
        assert_eq!(answers("مواعيد الصلاة", &settings).len(), 6);
        assert_eq!(answers("هجري", &settings).len(), 1);
        assert_eq!(answers("hijri 2024-07-07", &settings).len(), 1);
        assert!(answers("chrome", &settings).is_empty());
    }
}
