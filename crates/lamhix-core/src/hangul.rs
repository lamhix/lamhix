//! Korean syllables and the keys they are typed with: "한" is one character and three keys.

const LEADS: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const VOWELS: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
const TAILS: &str = "ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";
/// Letters that take two keys.
const PAIRS: [(char, [char; 2]); 18] = [
    ('ㅘ', ['ㅗ', 'ㅏ']),
    ('ㅙ', ['ㅗ', 'ㅐ']),
    ('ㅚ', ['ㅗ', 'ㅣ']),
    ('ㅝ', ['ㅜ', 'ㅓ']),
    ('ㅞ', ['ㅜ', 'ㅔ']),
    ('ㅟ', ['ㅜ', 'ㅣ']),
    ('ㅢ', ['ㅡ', 'ㅣ']),
    ('ㄳ', ['ㄱ', 'ㅅ']),
    ('ㄵ', ['ㄴ', 'ㅈ']),
    ('ㄶ', ['ㄴ', 'ㅎ']),
    ('ㄺ', ['ㄹ', 'ㄱ']),
    ('ㄻ', ['ㄹ', 'ㅁ']),
    ('ㄼ', ['ㄹ', 'ㅂ']),
    ('ㄽ', ['ㄹ', 'ㅅ']),
    ('ㄾ', ['ㄹ', 'ㅌ']),
    ('ㄿ', ['ㄹ', 'ㅍ']),
    ('ㅀ', ['ㄹ', 'ㅎ']),
    ('ㅄ', ['ㅂ', 'ㅅ']),
];
const FIRST: u32 = '가' as u32;
const LAST: u32 = '힣' as u32;

fn at(letters: &str, letter: char) -> Option<u32> {
    letters.chars().position(|l| l == letter).map(|i| i as u32)
}

fn pair(first: char, second: char) -> Option<char> {
    let found = PAIRS.iter().find(|(_, keys)| *keys == [first, second]);
    found.map(|(letter, _)| *letter)
}

/// Every syllable as the letters on the keys that type it.
pub fn split(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut push = |letter: char| match PAIRS.iter().find(|(double, _)| *double == letter) {
        Some((_, keys)) => out.extend(keys),
        None => out.push(letter),
    };
    for c in text.chars() {
        let code = c as u32;
        if !(FIRST..=LAST).contains(&code) {
            push(c);
            continue;
        }
        let code = code - FIRST;
        let letter = |letters: &str, i: u32| letters.chars().nth(i as usize);
        let tail = (code % 28).checked_sub(1);
        letter(LEADS, code / 588).map(&mut push);
        letter(VOWELS, code % 588 / 28).map(&mut push);
        tail.and_then(|i| letter(TAILS, i)).map(&mut push);
    }
    out
}

/// The letters put together into syllables, as a Korean keyboard does while you type.
pub fn join(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let vowel = |i: usize| letters.get(i).is_some_and(|c| VOWELS.contains(*c));
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = letters.get(i) {
        i += 1;
        let Some(lead) = at(LEADS, c).filter(|_| vowel(i)) else {
            out.push(c);
            continue;
        };
        let mut middle = letters[i];
        i += 1;
        if let Some(both) = letters.get(i).and_then(|next| pair(middle, *next)) {
            middle = both;
            i += 1;
        }
        // A letter with a vowel after it begins the next syllable.
        let mut tail = 0;
        if let Some(&next) = letters.get(i)
            && !vowel(i + 1)
            && let Some(one) = at(TAILS, next)
        {
            tail = one + 1;
            i += 1;
            if let Some(both) = letters.get(i).and_then(|second| pair(next, *second))
                && !vowel(i + 1)
                && let Some(both) = at(TAILS, both)
            {
                tail = both + 1;
                i += 1;
            }
        }
        let middle = at(VOWELS, middle).unwrap_or_default();
        out.extend(char::from_u32(FIRST + lead * 588 + middle * 28 + tail));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_joins() {
        for (word, keys) in [
            ("안녕하세요", "ㅇㅏㄴㄴㅕㅇㅎㅏㅅㅔㅇㅛ"),
            ("값이", "ㄱㅏㅂㅅㅇㅣ"),
            ("과일", "ㄱㅗㅏㅇㅣㄹ"),
            ("읽다 ok", "ㅇㅣㄹㄱㄷㅏ ok"),
            ("ㅋㅋ", "ㅋㅋ"),
        ] {
            assert_eq!(split(word), keys);
            assert_eq!(join(keys), word);
        }
        assert_eq!(join("ㄱㅏㅂㅅㅏ"), "갑사");
    }
}
