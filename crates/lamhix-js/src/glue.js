// Runs before the extension and makes what it can use: fetch, setTimeout, console and
// lamhix.storage. `native` is what Rust lends it (engine.rs). It stays in here, and every
// limit is checked in Rust, so an extension gains nothing by changing what it finds.
((native, file) => {
  const { parse, stringify } = JSON;
  const { entries, freeze } = Object;
  let last = 0;

  const show = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value}\n${value.stack ?? ""}`;
    try {
      return stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const log = (...values) => native.log(values.map(show).join(" "));
  globalThis.console = { log, info: log, debug: log, warn: log, error: log };

  const timers = new Map();
  globalThis.setTimeout = (run, ms = 0, ...args) => {
    timers.set(++last, () => run(...args));
    native.timer(last, Number(ms) || 0);
    return last;
  };
  globalThis.clearTimeout = (id) => void timers.delete(id);

  const requests = new Map();
  globalThis.fetch = async (url, { method = "GET", headers = {}, body } = {}) => {
    if (body !== undefined && body !== null && typeof body !== "string") {
      throw new TypeError("the body of a fetch must be text: use JSON.stringify");
    }
    const pairs = Array.isArray(headers) ? headers : entries(headers);
    const request = {
      url: String(url),
      method: String(method),
      headers: pairs.map(([name, value]) => [String(name), String(value)]),
      body: body ?? null,
    };
    const id = ++last;
    const answer = await new Promise((resolve, reject) => {
      requests.set(id, { resolve, reject });
      native.fetch(id, stringify(request));
    });
    return {
      ok: answer.status >= 200 && answer.status < 300,
      status: answer.status,
      url: answer.url,
      headers: { get: (name) => answer.headers[String(name).toLowerCase()] ?? null },
      text: async () => answer.body,
      json: async () => parse(answer.body),
    };
  };

  // Each value as the JSON text of it, so what an extension does to one it was given
  // changes nothing until it is set.
  let kept = new Map(entries(parse(native.load())).map(([key, value]) => [key, stringify(value)]));
  const keep = (key, value) => {
    const next = new Map(kept);
    if (value === undefined) next.delete(String(key));
    else next.set(String(key), stringify(value) ?? "null");
    native.save(`{${[...next].map(([key, json]) => `${stringify(key)}:${json}`).join(",")}}`);
    kept = next;
  };
  globalThis.lamhix = freeze({
    storage: freeze({
      get: (key) => (kept.has(String(key)) ? parse(kept.get(String(key))) : undefined),
      set: keep,
      remove: (key) => keep(key, undefined),
      keys: () => [...kept.keys()],
    }),
  });

  const answer = async (id, run, done) => {
    try {
      const value = await run();
      native.reply(id, stringify(value === undefined || value === null ? done : { type: "items", id, items: value }));
    } catch (error) {
      if (error instanceof Error) log(error);
      // Where in the extension it happened, for whoever writes it.
      const at = String(error?.stack ?? "").split("\n").map((line) => line.split(`${file}:`)[1]);
      const line = parseInt(at.find((rest) => rest), 10);
      const message = error === null ? "it ran out of memory" : String(error?.message ?? error);
      native.reply(id, stringify({ type: "error", id, message: line ? `${message} (${file}, line ${line})` : message }));
    }
  };

  let program = {};
  return {
    load: (search, action) => {
      program = { search, action };
    },
    search: (id, query) => void answer(id, () => program.search(query), { type: "items", id, items: [] }),
    action: (id, action, query) =>
      void answer(
        id,
        () => {
          if (!program.action) throw new Error("it doesn't export `action`");
          return program.action(action, query);
        },
        { type: "close", id },
      ),
    fetched: (id, error, response) => {
      const { resolve, reject } = requests.get(id);
      requests.delete(id);
      if (error) reject(new Error(error));
      else resolve(parse(response));
    },
    fire: (id) => {
      const run = timers.get(id);
      timers.delete(id);
      run?.();
    },
  };
})
