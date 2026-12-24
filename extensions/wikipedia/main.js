// Made from main.ts by `npm run build`: change that one.

// wikipedia/main.ts
var search = async (query) => {
  const typed = query.trim();
  if (!typed) return [{ title: "Type what to look up", subtitle: "For example: wp Petra", action: { type: "run", id: "stay" } }];
  const answer = await fetch(
    `https://${language(typed)}.wikipedia.org/w/api.php?action=query&generator=prefixsearch&gpssearch=${encodeURIComponent(typed)}&gpslimit=6&redirects=1&prop=extracts|info|description&exintro=1&explaintext=1&exsentences=2&exlimit=max&inprop=url&format=json&formatversion=2`
  );
  const { error, query: found } = await answer.json();
  if (!answer.ok || error) throw new Error("Wikipedia is busy. Try again in a moment");
  const pages = found?.pages ?? [];
  if (!pages.length) return [{ title: `No article starts with “${typed}”`, action: { type: "run", id: "stay" } }];
  return pages.sort((a, b) => a.index - b.index).map((page) => ({
    title: page.title,
    subtitle: page.extract?.replace(/\s+/g, " ").trim() || page.description,
    action: { type: "open", target: page.fullurl }
  }));
};
var action = (_id, query) => search(query);
function language(text) {
  if (/\p{Script=Arabic}/u.test(text)) return "ar";
  if (/\p{Script=Cyrillic}/u.test(text)) return "ru";
  if (/\p{Script=Greek}/u.test(text)) return "el";
  return "en";
}
export {
  action,
  search
};
