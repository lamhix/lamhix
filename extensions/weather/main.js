// Made from main.ts by `npm run build`: change that one.

// weather/main.ts
var search = async (query) => {
  if (!query.trim()) {
    const home = lamhix.storage.get("home");
    if (home) return forecast(home);
    return [
      {
        title: "Type a city",
        subtitle: "For example: weather Amman",
        action: { type: "run", id: "stay" }
      }
    ];
  }
  const typed = query.trim();
  let places = await find(typed);
  if (!places.length && typed.endsWith("ه")) places = await find(`${typed.slice(0, -1)}ة`);
  const [first, ...others] = places;
  if (!first) return [{ title: `No city called “${typed}”`, action: { type: "run", id: "stay" } }];
  return [...await forecast(first), ...others.map(other)];
};
var action = async (id, query) => {
  if (id === "stay") return search(query);
  if (id === "unit") {
    lamhix.storage.set("fahrenheit", !lamhix.storage.get("fahrenheit"));
    return search(query);
  }
  const [what, json = ""] = split(id);
  const place = JSON.parse(json);
  if (what === "home") lamhix.storage.set("home", place);
  return forecast(place);
};
function split(id) {
  const at = id.indexOf(":");
  return [id.slice(0, at), id.slice(at + 1)];
}
async function find(name) {
  const language = /\p{Script=Arabic}/u.test(name) ? "ar" : /\p{Script=Cyrillic}/u.test(name) ? "ru" : "en";
  const { results = [] } = await ask(
    `https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(spelled(name))}&count=4&language=${language}`
  );
  return results.map((found) => ({
    name: found.name,
    region: [found.admin1, found.country].filter((part) => part && part !== found.name).join(", "),
    latitude: found.latitude,
    longitude: found.longitude
  }));
}
var CITIES = [
  "عمّان",
  "إربد",
  "أبو ظبي",
  "أبوظبي",
  "الإسكندرية",
  "الإسماعيلية",
  "أسوان",
  "أسيوط",
  "أربيل",
  "أريحا",
  "أبها",
  "الأحساء",
  "إدلب",
  "إسطنبول",
  "أنقرة",
  "أنطاليا",
  "أم درمان",
  "أغادير",
  "أثينا",
  "أمستردام"
];
var plain = (name) => name.replace(/[\u064B-\u0652]/g, "").replace(/[أإآ]/g, "ا").replace(/ة$/, "ه");
var spelled = (name) => CITIES.find((city) => plain(city) === plain(name)) ?? name;
async function forecast(place) {
  const fahrenheit = Boolean(lamhix.storage.get("fahrenheit"));
  const { current, daily } = await ask(
    `https://api.open-meteo.com/v1/forecast?latitude=${place.latitude}&longitude=${place.longitude}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=4&timezone=auto${fahrenheit ? "&temperature_unit=fahrenheit&wind_speed_unit=mph" : ""}`
  );
  const degrees = (value) => `${Math.round(value ?? NaN)}°`;
  const [sky, icon] = look(current.weather_code, current.is_day === 1);
  const rows = [
    {
      title: `${degrees(current.temperature_2m)}${fahrenheit ? "F" : "C"}  ${place.name}`,
      subtitle: [
        sky,
        `feels like ${degrees(current.apparent_temperature)}`,
        `wind ${Math.round(current.wind_speed_10m)} ${fahrenheit ? "mph" : "km/h"}`,
        place.region
      ].join(" · "),
      icon
    }
  ];
  daily.time.forEach((day, i) => {
    const [sky2, icon2] = look(daily.weather_code[i] ?? 0, true);
    const rain = daily.precipitation_probability_max[i];
    rows.push({
      title: `${dayName(day, i)}  ${degrees(daily.temperature_2m_max[i])} / ${degrees(daily.temperature_2m_min[i])}`,
      subtitle: rain ? `${sky2} · ${rain}% chance of rain` : sky2,
      icon: icon2
    });
  });
  const home = lamhix.storage.get("home");
  if (home?.latitude !== place.latitude || home.longitude !== place.longitude) {
    rows.push({
      title: `Make ${place.name} my city`,
      subtitle: "Shown when you type only weather",
      icon: "📍",
      action: { type: "run", id: `home:${JSON.stringify(place)}` }
    });
  }
  rows.push({
    title: fahrenheit ? "Show in °C" : "Show in °F",
    icon: "🌡️",
    action: { type: "run", id: "unit" }
  });
  return rows;
}
var other = (place) => ({
  title: place.name,
  subtitle: place.region,
  icon: "🔎",
  action: { type: "run", id: `show:${JSON.stringify(place)}` }
});
function dayName(day, i) {
  if (i === 0) return "Today";
  if (i === 1) return "Tomorrow";
  const names = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  return names[(/* @__PURE__ */ new Date(`${day}T12:00:00Z`)).getUTCDay()] ?? day;
}
function look(code, day) {
  if (code === 0) return ["Clear", day ? "☀️" : "🌙"];
  if (code <= 2) return ["Partly cloudy", day ? "🌤️" : "☁️"];
  if (code === 3) return ["Cloudy", "☁️"];
  if (code <= 48) return ["Fog", "🌫️"];
  if (code <= 57) return ["Drizzle", "🌦️"];
  if (code <= 67) return ["Rain", "🌧️"];
  if (code <= 77) return ["Snow", "🌨️"];
  if (code <= 82) return ["Showers", "🌧️"];
  if (code <= 86) return ["Snow showers", "🌨️"];
  return ["Thunderstorm", "⛈️"];
}
async function ask(url) {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`open-meteo.com answered ${answer.status}. Try again in a moment`);
  return answer.json();
}
export {
  action,
  search
};
