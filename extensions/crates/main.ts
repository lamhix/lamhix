// Search crates.io. Enter opens the documentation; the rows for one crate are a step away.

interface Crate {
  name: string;
  max_stable_version: string | null;
  max_version: string;
  description: string | null;
  downloads: number;
  repository: string | null;
}

export const search: Lamhix.Search = async (query) => {
  const typed = query.trim();
  if (!typed) return [{ title: "Type the name of a crate", subtitle: "For example: crate serde", action: { type: "run", id: "stay" } }];
  const answer = await fetch(`https://crates.io/api/v1/crates?per_page=8&q=${encodeURIComponent(typed)}`);
  if (!answer.ok) throw new Error(`crates.io answered ${answer.status}. Try again in a moment`);
  const crates: Crate[] = (await answer.json()).crates;
  const [first] = crates;
  if (!first) return [{ title: `No crate for “${typed}”`, action: { type: "run", id: "stay" } }];
  const rows = crates.map((crate): Lamhix.Item => ({
    title: `${crate.name}  ${version(crate)}`,
    subtitle: [`${short(crate.downloads)} downloads`, crate.description?.replace(/\s+/g, " ").trim()].filter(Boolean).join(" · "),
    action: { type: "open", target: `https://docs.rs/${crate.name}` },
  }));
  // For the best match, what else you may want of it.
  const line = `${first.name} = "${version(first)}"`;
  rows.splice(1, 0, { title: line, subtitle: "Copy the line for Cargo.toml", icon: "📋", action: { type: "copy", text: line } });
  if (first.repository?.startsWith("https://")) {
    rows.splice(2, 0, { title: "Open its repository", subtitle: first.repository, icon: "🔗", action: { type: "open", target: first.repository } });
  }
  return rows;
};

export const action: Lamhix.Act = (_id, query) => search(query);

const version = (crate: Crate) => crate.max_stable_version ?? crate.max_version;

function short(count: number): string {
  if (count >= 1e9) return `${(count / 1e9).toFixed(1)}B`;
  if (count >= 1e6) return `${(count / 1e6).toFixed(1)}M`;
  if (count >= 1e3) return `${Math.round(count / 1e3)}K`;
  return String(count);
}
