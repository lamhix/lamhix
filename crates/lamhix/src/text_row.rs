use std::ops::Range;

use gpui::{Pixels, ShapedLine, px};
use lamhix_core::ai::markdown::right_to_left;
use unicode_segmentation::UnicodeSegmentation as _;

#[derive(Debug, Clone, PartialEq)]
struct Cluster {
    bytes: Range<usize>,
    left: Pixels,
    right: Pixels,
    backwards: bool,
}

impl Cluster {
    fn place_of(&self, index: usize) -> Pixels {
        let share = (index - self.bytes.start) as f32 / self.bytes.len().max(1) as f32;
        let along = (self.right - self.left) * share;
        if self.backwards {
            self.right - along
        } else {
            self.left + along
        }
    }
}

pub struct Row {
    pub line: ShapedLine,
    pub left: Pixels,
    clusters: Vec<Cluster>,
}

impl Row {
    pub fn new(line: ShapedLine, left: Pixels) -> Self {
        let glyphs = line.runs.iter().flat_map(|run| run.glyphs.iter());
        let places: Vec<_> = glyphs.map(|one| (one.index, one.position.x)).collect();
        let clusters = clusters(&line.text, &places, line.width);
        Self {
            line,
            left,
            clusters,
        }
    }

    pub fn place_of(&self, index: usize) -> Pixels {
        self.left + place_of(&self.clusters, index)
    }

    pub fn index_at(&self, x: Pixels) -> usize {
        index_at(&self.line.text, &self.clusters, x - self.left)
    }

    pub fn spans(&self, range: Range<usize>) -> Vec<Range<Pixels>> {
        let spans = spans(&self.clusters, range).into_iter();
        spans
            .map(|span| self.left + span.start..self.left + span.end)
            .collect()
    }
}

fn clusters(text: &str, glyphs: &[(usize, Pixels)], width: Pixels) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    for (at, &(start, left)) in glyphs.iter().enumerate() {
        let right = glyphs.get(at + 1).map_or(width, |next| next.1).max(left);
        match clusters.last_mut() {
            Some(last) if last.bytes.start == start => last.right = right,
            _ => clusters.push(Cluster {
                bytes: start..text.len(),
                left,
                right,
                backwards: false,
            }),
        }
    }
    let mut starts: Vec<_> = clusters.iter().map(|one| one.bytes.start).collect();
    let in_sight = starts.clone();
    starts.sort_unstable();
    for (at, cluster) in clusters.iter_mut().enumerate() {
        let start = cluster.bytes.start;
        let next = starts.partition_point(|other| *other <= start);
        cluster.bytes.end = starts.get(next).copied().unwrap_or(text.len());
        let letter = text[start..].chars().next().unwrap_or(' ');
        cluster.backwards = if letter.is_alphanumeric() {
            right_to_left(letter.encode_utf8(&mut [0; 4]))
        } else if let Some(after) = in_sight.get(at + 1) {
            *after < start
        } else {
            at > 0 && in_sight[at - 1] > start
        };
    }
    clusters
}

fn place_of(clusters: &[Cluster], index: usize) -> Pixels {
    let holding = clusters.iter().find(|one| one.bytes.contains(&index));
    let holding = holding.or_else(|| clusters.iter().max_by_key(|one| one.bytes.end));
    holding.map_or(px(0.), |one| one.place_of(index.min(one.bytes.end)))
}

fn index_at(text: &str, clusters: &[Cluster], x: Pixels) -> usize {
    let under = clusters.iter().find(|one| x < one.right);
    let Some(under) = under.or(clusters.last()) else {
        return 0;
    };
    let letters = text[under.bytes.clone()].grapheme_indices(true);
    let letters = letters.map(|(at, _)| under.bytes.start + at);
    let distance = |at: &usize| f32::from(under.place_of(*at) - x).abs();
    letters
        .chain([under.bytes.end])
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(under.bytes.end)
}

fn spans(clusters: &[Cluster], range: Range<usize>) -> Vec<Range<Pixels>> {
    let mut spans: Vec<Range<Pixels>> = Vec::new();
    for cluster in clusters {
        let start = range.start.max(cluster.bytes.start);
        let end = range.end.min(cluster.bytes.end);
        if start >= end {
            continue;
        }
        let (from, to) = (cluster.place_of(start), cluster.place_of(end));
        let (from, to) = (from.min(to), from.max(to));
        match spans.last_mut() {
            Some(last) if from - last.end < px(0.5) => last.end = to,
            _ => spans.push(from..to),
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str, seen: &[usize]) -> Vec<Cluster> {
        let places = seen.iter().enumerate();
        let places: Vec<_> = places.map(|(at, ix)| (*ix, px(at as f32 * 10.))).collect();
        clusters(text, &places, px(seen.len() as f32 * 10.))
    }

    #[test]
    fn the_cursor_goes_from_left_to_right_in_english() {
        let row = row("abc", &[0, 1, 2]);
        let places = [0, 1, 2, 3].map(|index| place_of(&row, index));
        assert_eq!(places, [px(0.), px(10.), px(20.), px(30.)]);
        let found = [-5., 4., 6., 29., 90.].map(|x| index_at("abc", &row, px(x)));
        assert_eq!(found, [0, 0, 1, 3, 3]);
        assert_eq!(spans(&row, 1..3), [px(10.)..px(30.)]);
    }

    #[test]
    fn the_cursor_goes_from_right_to_left_in_arabic() {
        let text = "بيت";
        let row = row(text, &[4, 2, 0]);
        let places = [0, 2, 4, 6].map(|index| place_of(&row, index));
        assert_eq!(places, [px(30.), px(20.), px(10.), px(0.)]);
        let found = [-5., 9., 29., 90.].map(|x| index_at(text, &row, px(x)));
        assert_eq!(found, [6, 4, 0, 0]);
        assert_eq!(spans(&row, 2..6), [px(0.)..px(20.)]);
    }

    #[test]
    fn both_in_one_row() {
        let text = "ab بت 12";
        let row = row(text, &[0, 1, 2, 9, 10, 7, 5, 3]);
        assert_eq!(place_of(&row, 1), px(10.));
        assert_eq!(place_of(&row, 3), px(80.));
        assert_eq!(place_of(&row, 5), px(70.));
        assert_eq!(place_of(&row, text.len()), px(50.));
        assert_eq!(spans(&row, 0..5), [px(0.)..px(30.), px(70.)..px(80.)]);
    }

    #[test]
    fn letters_drawn_as_one_share_its_width() {
        let text = "لا";
        let row = row(text, &[0]);
        let places = [0, 2, 4].map(|index| place_of(&row, index));
        assert_eq!(places, [px(10.), px(5.), px(0.)]);
        assert_eq!(index_at(text, &row, px(5.)), 2);
        assert_eq!(place_of(&[], 0), px(0.));
        assert_eq!(index_at("", &[], px(7.)), 0);
    }
}
