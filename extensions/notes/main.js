// Made from main.ts by `npm run build`: change that one.

// notes/main.ts
var load = () => lamhix.storage.get("notes") ?? [];
var save = (notes) => lamhix.storage.set("notes", notes);
var search = (query) => list(query.trim());
var action = (id, query) => {
  const [what, which] = id.split(":");
  const notes = load();
  const note = notes.find((note2) => note2.id === Number(which));
  switch (what) {
    case "add": {
      const next = Math.max(0, ...notes.map((note2) => note2.id)) + 1;
      save([{ id: next, text: query.trim(), done: false, at: Date.now() }, ...notes]);
      return list("");
    }
    case "open":
      return note ? choices(note) : list("");
    case "done":
      save(notes.map((other) => other === note ? { ...other, done: !other.done } : other));
      return list("");
    case "delete":
      save(notes.filter((other) => other !== note));
      return list("");
    default:
      return list("");
  }
};
function list(typed) {
  const words = fold(typed).split(/\s+/).filter(Boolean);
  const notes = load();
  const found = notes.filter((note) => words.every((word) => fold(note.text).includes(word))).sort((a, b) => Number(a.done) - Number(b.done) || b.at - a.at);
  const rows = found.map(
    (note) => ({
      title: note.text,
      subtitle: `${note.done ? "Done · " : ""}${when(note.at)}`,
      icon: note.done ? "✅" : "📝",
      action: { type: "run", id: `open:${note.id}` }
    })
  );
  if (typed && !notes.some((note) => note.text === typed)) {
    rows.unshift({ title: `Write down “${typed}”`, icon: "➕", action: { type: "run", id: "add" } });
  }
  if (!rows.length) {
    rows.push({ title: "Nothing written down yet", subtitle: "For example: note buy coffee", action: { type: "run", id: "stay" } });
  }
  return rows;
}
function choices(note) {
  return [
    { title: "Copy", subtitle: note.text, icon: "📋", action: { type: "copy", text: note.text } },
    { title: "Paste where I was typing", icon: "⤵️", action: { type: "paste", text: note.text } },
    { title: note.done ? "Not done yet" : "Done", icon: "✅", action: { type: "run", id: `done:${note.id}` } },
    { title: "Back to all notes", icon: "↩️", action: { type: "run", id: "stay" } },
    { title: "Delete it", icon: "🗑️", action: { type: "run", id: `delete:${note.id}` } }
  ];
}
var fold = (text) => text.toLowerCase().replace(/[\u064B-\u0652\u0640]/g, "").replace(/[أإآ]/g, "ا").replace(/ة/g, "ه").replace(/ى/g, "ي");
function when(at) {
  const days = Math.floor((startOfDay(Date.now()) - startOfDay(at)) / 864e5);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return days < 30 ? `${days} days ago` : new Date(at).toISOString().slice(0, 10);
}
var startOfDay = (at) => new Date(at).setHours(0, 0, 0, 0);
export {
  action,
  search
};
