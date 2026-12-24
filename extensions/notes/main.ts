// Notes and things to do, kept on this computer. Type to write a new one or find an old one.

interface Note {
  id: number;
  text: string;
  done: boolean;
  at: number;
}

const load = (): Note[] => lamhix.storage.get("notes") ?? [];
const save = (notes: Note[]) => lamhix.storage.set("notes", notes);

export const search: Lamhix.Search = (query) => list(query.trim());

export const action: Lamhix.Act = (id, query) => {
  const [what, which] = id.split(":");
  const notes = load();
  const note = notes.find((note) => note.id === Number(which));
  switch (what) {
    case "add": {
      const next = Math.max(0, ...notes.map((note) => note.id)) + 1;
      save([{ id: next, text: query.trim(), done: false, at: Date.now() }, ...notes]);
      return list("");
    }
    case "open":
      return note ? choices(note) : list("");
    case "done":
      save(notes.map((other) => (other === note ? { ...other, done: !other.done } : other)));
      return list("");
    case "delete":
      save(notes.filter((other) => other !== note));
      return list("");
    default:
      return list("");
  }
};

function list(typed: string): Lamhix.Item[] {
  const words = fold(typed).split(/\s+/).filter(Boolean);
  const notes = load();
  const found = notes
    .filter((note) => words.every((word) => fold(note.text).includes(word)))
    // What is done goes last.
    .sort((a, b) => Number(a.done) - Number(b.done) || b.at - a.at);
  const rows = found.map(
    (note): Lamhix.Item => ({
      title: note.text,
      subtitle: `${note.done ? "Done · " : ""}${when(note.at)}`,
      icon: note.done ? "✅" : "📝",
      action: { type: "run", id: `open:${note.id}` },
    }),
  );
  if (typed && !notes.some((note) => note.text === typed)) {
    rows.unshift({ title: `Write down “${typed}”`, icon: "➕", action: { type: "run", id: "add" } });
  }
  if (!rows.length) {
    rows.push({ title: "Nothing written down yet", subtitle: "For example: note buy coffee", action: { type: "run", id: "stay" } });
  }
  return rows;
}

function choices(note: Note): Lamhix.Item[] {
  return [
    { title: "Copy", subtitle: note.text, icon: "📋", action: { type: "copy", text: note.text } },
    { title: "Paste where I was typing", icon: "⤵️", action: { type: "paste", text: note.text } },
    { title: note.done ? "Not done yet" : "Done", icon: "✅", action: { type: "run", id: `done:${note.id}` } },
    { title: "Back to all notes", icon: "↩️", action: { type: "run", id: "stay" } },
    { title: "Delete it", icon: "🗑️", action: { type: "run", id: `delete:${note.id}` } },
  ];
}

/** Without case, and Arabic in one spelling. */
const fold = (text: string) =>
  text
    .toLowerCase()
    .replace(/[\u064B-\u0652\u0640]/g, "")
    .replace(/[أإآ]/g, "ا")
    .replace(/ة/g, "ه")
    .replace(/ى/g, "ي");

function when(at: number): string {
  const days = Math.floor((startOfDay(Date.now()) - startOfDay(at)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return days < 30 ? `${days} days ago` : new Date(at).toISOString().slice(0, 10);
}

const startOfDay = (at: number) => new Date(at).setHours(0, 0, 0, 0);
