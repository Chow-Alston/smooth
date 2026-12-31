use std::ops::Range;
use std::sync::OnceLock;

pub const GROUPS: [&str; 9] = ["Smileys", "People", "Animals and nature", "Food and drink", "Travel and places", "Activities", "Objects", "Symbols", "Flags"];

#[derive(Debug, PartialEq)]
pub struct Emoji {
    pub sign: &'static str,
    pub name: &'static str,
    pub words: &'static str,
    pub group: usize,
}

pub fn all() -> &'static [Emoji] {
    static ALL: OnceLock<Vec<Emoji>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut group = 0;
        let read = |line: &'static str| {
            if let Some(n) = line.strip_prefix('=') {
                group = n.parse().unwrap_or(group);
                return None;
            }
            let mut parts = line.split('\t');
            Some(Emoji { sign: parts.next()?, name: parts.next()?, words: parts.next()?, group })
        };
        include_str!("emoji.txt").lines().filter_map(read).collect()
    })
}

#[derive(Default)]
pub struct Emojis {
    pub known: Vec<&'static Emoji>,
    pub found: Vec<&'static Emoji>,
    pub group: Option<usize>,
    pub at: usize,
    pub sections: bool,
}

impl Emojis {
    pub fn new(shown: impl Fn(char) -> bool) -> Self {
        let known: Vec<_> = all().iter().filter(|e| e.sign.chars().next().is_some_and(|c| c < '\u{1F000}' || shown(c))).collect();
        Self { found: known.clone(), known, sections: true, ..Default::default() }
    }
    pub fn find(&mut self, query: &str) {
        let of_group = self.known.iter().copied().filter(|e| self.group.is_none_or(|g| g == e.group));
        self.at = 0;
        self.sections = query.trim().is_empty();
        if self.sections {
            self.found = of_group.collect();
            return;
        }
        let score = |e: &'static Emoji| if e.sign == query.trim() { Some(i32::MAX) } else { crate::search::among(query, e.name, e.words.split(',')) };
        let mut scored: Vec<_> = of_group.filter_map(|e| Some((score(e)?, e))).collect();
        scored.sort_by_key(|s| std::cmp::Reverse(s.0));
        self.found = scored.into_iter().map(|s| s.1).collect();
    }
    pub fn chosen(&self) -> Option<&'static Emoji> {
        self.found.get(self.at).copied()
    }
    pub fn rows(&self, cols: usize) -> Vec<Range<usize>> {
        let mut rows = vec![];
        let mut from = 0;
        for section in self.found.chunk_by(|a, b| !self.sections || a.group == b.group) {
            let end = from + section.len();
            rows.extend((from..end).step_by(cols).map(|i| i..(i + cols).min(end)));
            from = end;
        }
        rows
    }
    pub fn step(&mut self, cols: usize, by: isize) {
        let rows = self.rows(cols);
        let Some(now) = rows.iter().position(|r| r.contains(&self.at)) else { return };
        let to = &rows[now.saturating_add_signed(by).min(rows.len() - 1)];
        self.at = (to.start + self.at - rows[now].start).min(to.end - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_an_emoji_of_a_group() {
        assert!(all().len() > 1900);
        assert!(all().iter().all(|e| !e.sign.is_empty() && !e.name.is_empty()));
        assert!((0..GROUPS.len()).all(|g| all().iter().any(|e| e.group == g)));
        assert!(all().is_sorted_by_key(|e| e.group));
    }
    #[test]
    fn an_emoji_is_found_by_its_name_and_by_what_it_means() {
        let mut e = Emojis::new(|_| true);
        for (typed, sign) in [("grinning face", "😀"), ("thumbs up", "👍️"), ("pizza", "🍕"), ("euro sign", "€"), ("turkey flag", "🇹🇷"), ("🍕", "🍕")] {
            e.find(typed);
            assert!(e.found.iter().take(3).any(|x| x.sign == sign), "{typed}: {:?}", e.found.iter().take(5).collect::<Vec<_>>());
        }
        e.find("lol");
        assert!(e.found.iter().any(|x| x.sign == "😂"));
        e.group = Some(3);
        e.find("grinning");
        assert!(e.found.iter().all(|x| x.group == 3));
        e.find("qqqq");
        assert!(e.found.is_empty() && e.chosen().is_none());
        e.step(12, 1);
    }
    #[test]
    fn up_and_down_keep_the_column_over_the_edge_of_a_section() {
        let mut e = Emojis::new(|_| true);
        let first = e.found.iter().filter(|x| x.group == 0).count();
        e.at = 5;
        e.step(12, -1);
        assert_eq!(e.at, 5);
        e.step(12, 1);
        assert_eq!(e.at, 17);
        e.at = first - 1;
        let column = (first - 1) % 12;
        e.step(12, 1);
        assert_eq!(e.at, first + column);
        e.step(12, -1);
        assert_eq!(e.at, first - 1);
        e.step(12, 10_000);
        assert!(e.at < e.found.len() && e.at + 12 >= e.found.len());
    }
    #[test]
    fn what_the_font_does_not_have_is_left_out() {
        let e = Emojis::new(|c| c != '😀');
        assert!(e.known.iter().all(|x| x.sign != "😀") && e.known.iter().any(|x| x.sign == "€"));
    }
}
