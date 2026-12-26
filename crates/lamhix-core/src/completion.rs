//! What is left of a result's name after what you typed, offered in the search field.

use crate::items::Item;
use crate::results::highlight_query;

/// The rest of `item`'s name when `query` is how it begins: "een" for "lock scr" and Lock
/// Screen. `None` where there is nothing to complete, or the row is no name but an answer,
/// a copy or a web search.
pub fn rest<'a>(query: &str, item: &'a Item) -> Option<&'a str> {
    if item.large
        || item.id.starts_with("web:")
        || query.contains('\n')
        || crate::clipboard::is_mode(query)
    {
        return None;
    }
    let typed = highlight_query(query).trim_start();
    let mut rest = item.title.chars();
    for c in typed.chars() {
        let same = rest.next()?;
        if c != same && !c.to_lowercase().eq(same.to_lowercase()) {
            return None;
        }
    }
    let rest = rest.as_str();
    // The field is drawn from left to right, so the rest of an Arabic name would stand on
    // the wrong side of it.
    let shown = !typed.is_empty() && !rest.is_empty() && !rest.ends_with('…');
    (shown && !rest.chars().any(right_to_left)).then_some(rest)
}

fn right_to_left(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Action;

    fn row(id: &str, title: &str) -> Item {
        Item::new(id, title, Action::Copy(title.into()))
    }

    #[test]
    fn the_rest_of_the_name_is_offered() {
        let lock = row("cmd:lock", "Lock Screen");
        assert_eq!(rest("lock scr", &lock), Some("een"));
        assert_eq!(rest("L", &lock), Some("ock Screen"));
        assert_eq!(rest("lock ", &lock), Some("Screen"));
        assert_eq!(rest("lock screen", &lock), None, "all of it is typed");
        assert_eq!(rest("screen", &lock), None, "not how it begins");
        assert_eq!(rest("", &lock), None);
        assert_eq!(rest("éco", &row("a", "École")), Some("le"));
    }

    #[test]
    fn a_prefix_stays_in_front() {
        assert_eq!(rest("f inv", &row("a", "invoice.pdf")), Some("oice.pdf"));
        assert_eq!(rest(":fi", &row("a", "Fire")), Some("re"));
        assert_eq!(rest("f ", &row("a", "invoice.pdf")), None);
    }

    #[test]
    fn only_names_are_completed() {
        assert_eq!(rest("sea", &row("web:google", "Search Google")), None);
        assert_eq!(rest("3", &row("calc", "3,144").large()), None);
        assert_eq!(rest("clip hel", &row("clip:1", "hello there")), None);
        assert_eq!(rest("lo\nck", &row("a", "lo ck")), None);
        assert_eq!(rest("fo صو", &row("a", "صور")), None);
        assert_eq!(rest("lon", &row("a", "long na…")), None);
    }
}
