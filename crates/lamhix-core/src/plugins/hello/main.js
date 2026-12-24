// @ts-check
/// <reference path="./lamhix.d.ts" />

/**
 * The rows for what was typed after "hi ".
 * @type {Lamhix.Search}
 */
export function search(name) {
  return greet(name, false);
}

/**
 * Enter on a row whose action is "run". New rows replace the old ones; with nothing to
 * return, Lamhix closes.
 * @type {Lamhix.Act}
 */
export function action(id, name) {
  if (id === "louder") return greet(name, true);
}

/**
 * @param {string} name
 * @param {boolean} loud
 * @returns {Lamhix.Item[]}
 */
function greet(name, loud) {
  let greeting = `Hello, ${name || "there"}!`;
  if (loud) greeting = greeting.toUpperCase();
  return [
    {
      title: greeting,
      subtitle: "Enter copies it",
      action: { type: "copy", text: greeting },
    },
    {
      title: "Say it louder",
      icon: "📣",
      action: { type: "run", id: "louder" },
    },
    {
      title: "Search the web for it",
      icon: "🔎",
      action: { type: "open", target: `https://duckduckgo.com/?q=${encodeURIComponent(name)}` },
    },
  ];
}
