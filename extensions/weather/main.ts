// The weather now and in the next days, from open-meteo.com. It remembers one city, shown
// when nothing is typed.

interface Place {
  name: string;
  region: string;
  latitude: number;
  longitude: number;
}

interface Forecast {
  current: {
    temperature_2m: number;
    apparent_temperature: number;
    weather_code: number;
    wind_speed_10m: number;
    is_day: number;
  };
  daily: {
    time: string[];
    weather_code: number[];
    temperature_2m_max: number[];
    temperature_2m_min: number[];
    precipitation_probability_max: (number | null)[];
  };
}

export const search: Lamhix.Search = async (query) => {
  if (!query.trim()) {
    const home: Place | undefined = lamhix.storage.get("home");
    if (home) return forecast(home);
    return [
      {
        title: "Type a city",
        subtitle: "For example: weather Amman",
        action: { type: "run", id: "stay" },
      },
    ];
  }
  const typed = query.trim();
  let places = await find(typed);
  // القاهره is how many type القاهرة.
  if (!places.length && typed.endsWith("ه")) places = await find(`${typed.slice(0, -1)}ة`);
  const [first, ...others] = places;
  if (!first) return [{ title: `No city called “${typed}”`, action: { type: "run", id: "stay" } }];
  return [...(await forecast(first)), ...others.map(other)];
};

export const action: Lamhix.Act = async (id, query) => {
  if (id === "stay") return search(query);
  if (id === "unit") {
    lamhix.storage.set("fahrenheit", !lamhix.storage.get("fahrenheit"));
    return search(query);
  }
  const [what, json = ""] = split(id);
  const place: Place = JSON.parse(json);
  if (what === "home") lamhix.storage.set("home", place);
  return forecast(place);
};

/** "home:{…}" as "home" and "{…}". */
function split(id: string): [string, string] {
  const at = id.indexOf(":");
  return [id.slice(0, at), id.slice(at + 1)];
}

async function find(name: string): Promise<Place[]> {
  const language = /\p{Script=Arabic}/u.test(name) ? "ar" : /\p{Script=Cyrillic}/u.test(name) ? "ru" : "en";
  const { results = [] } = await ask(
    `https://geocoding-api.open-meteo.com/v1/search?name=${encodeURIComponent(spelled(name))}&count=4&language=${language}`,
  );
  return results.map((found: any) => ({
    name: found.name,
    region: [found.admin1, found.country].filter((part) => part && part !== found.name).join(", "),
    latitude: found.latitude,
    longitude: found.longitude,
  }));
}

// The service finds these only as they are written in full, which hardly anyone types.
const CITIES = [
  "عمّان", "إربد", "أبو ظبي", "أبوظبي", "الإسكندرية", "الإسماعيلية", "أسوان", "أسيوط", "أربيل", "أريحا",
  "أبها", "الأحساء", "إدلب", "إسطنبول", "أنقرة", "أنطاليا", "أم درمان", "أغادير", "أثينا", "أمستردام",
];

const plain = (name: string) =>
  name
    .replace(/[\u064B-\u0652]/g, "")
    .replace(/[أإآ]/g, "ا")
    .replace(/ة$/, "ه");

const spelled = (name: string) => CITIES.find((city) => plain(city) === plain(name)) ?? name;

async function forecast(place: Place): Promise<Lamhix.Item[]> {
  const fahrenheit = Boolean(lamhix.storage.get("fahrenheit"));
  const { current, daily }: Forecast = await ask(
    `https://api.open-meteo.com/v1/forecast?latitude=${place.latitude}&longitude=${place.longitude}` +
      "&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day" +
      "&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max" +
      `&forecast_days=4&timezone=auto${fahrenheit ? "&temperature_unit=fahrenheit&wind_speed_unit=mph" : ""}`,
  );
  const degrees = (value: number | undefined) => `${Math.round(value ?? NaN)}°`;
  const [sky, icon] = look(current.weather_code, current.is_day === 1);
  const rows: Lamhix.Item[] = [
    {
      title: `${degrees(current.temperature_2m)}${fahrenheit ? "F" : "C"}  ${place.name}`,
      subtitle: [
        sky,
        `feels like ${degrees(current.apparent_temperature)}`,
        `wind ${Math.round(current.wind_speed_10m)} ${fahrenheit ? "mph" : "km/h"}`,
        place.region,
      ].join(" · "),
      icon,
    },
  ];
  daily.time.forEach((day, i) => {
    const [sky, icon] = look(daily.weather_code[i] ?? 0, true);
    const rain = daily.precipitation_probability_max[i];
    rows.push({
      title: `${dayName(day, i)}  ${degrees(daily.temperature_2m_max[i])} / ${degrees(daily.temperature_2m_min[i])}`,
      subtitle: rain ? `${sky} · ${rain}% chance of rain` : sky,
      icon,
    });
  });
  const home: Place | undefined = lamhix.storage.get("home");
  if (home?.latitude !== place.latitude || home.longitude !== place.longitude) {
    rows.push({
      title: `Make ${place.name} my city`,
      subtitle: "Shown when you type only weather",
      icon: "📍",
      action: { type: "run", id: `home:${JSON.stringify(place)}` },
    });
  }
  rows.push({
    title: fahrenheit ? "Show in °C" : "Show in °F",
    icon: "🌡️",
    action: { type: "run", id: "unit" },
  });
  return rows;
}

const other = (place: Place): Lamhix.Item => ({
  title: place.name,
  subtitle: place.region,
  icon: "🔎",
  action: { type: "run", id: `show:${JSON.stringify(place)}` },
});

function dayName(day: string, i: number): string {
  if (i === 0) return "Today";
  if (i === 1) return "Tomorrow";
  const names = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
  return names[new Date(`${day}T12:00:00Z`).getUTCDay()] ?? day;
}

/** The weather codes of the World Meteorological Organization, as open-meteo.com uses them. */
function look(code: number, day: boolean): [string, string] {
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

async function ask(url: string): Promise<any> {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`open-meteo.com answered ${answer.status}. Try again in a moment`);
  return answer.json();
}
