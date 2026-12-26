//! Does a text look like writing or like noise? A page that lies on its side or upside down is
//! "read" without any error, but the result is a heap of letters and digits.

/// Frequent short words of languages with Latin letters. Upside-down text hardly ever has them.
const FREQUENT: &str = " the and of to in is for on with that this from by are was be at as it you we not or your have has will date total page \
der die das und ist nicht mit von zu den dem ein eine auf im am sich wir sie ich bei nach oder aus wird datum summe seite \
le la les des et est du une un dans pour que qui sur avec par vous nous pas au aux ce \
el los las y en con por para una del se no es su al \
il lo gli di che per con non una sono della del nel \
de het een van en dat niet voor met zijn op te \
o os as um uma do da dos das em com para ";

/// Below this share of plausible words a text is noise.
const NOISE_BELOW: f32 = 0.6;
/// Below this share it is worth trying the other three directions.
const DOUBT_BELOW: f32 = 0.85;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Legibility {
    /// Grows with every word that makes sense, so readings of the same page can be compared.
    pub(crate) score: i64,
    /// Share of the characters that stand in plausible words.
    pub(crate) share: f32,
    letters: usize,
    frequent: usize,
    words: usize,
}

impl Legibility {
    pub(crate) fn of(text: &str) -> Self {
        let mut sum = Self::default();
        let mut good = 0;
        for token in text.split_whitespace() {
            let word = token.trim_matches(|c: char| !c.is_alphanumeric());
            // A mark without letters says nothing: rows of dots, dashes and table lines.
            if word.is_empty() {
                continue;
            }
            let size = token.chars().count();
            sum.words += 1;
            sum.letters += size;
            // Single letters are what noise is made of, although some languages use them as words.
            let known = word.len() > 1 && FREQUENT.contains(&format!(" {} ", word.to_lowercase()));
            if known && has_plain_case(word) {
                sum.frequent += 1;
                sum.score += 3 * size as i64;
                good += size;
            } else if is_plausible(word) {
                sum.score += size as i64;
                good += size;
            } else {
                sum.score -= size as i64;
            }
        }
        if sum.letters > 0 {
            sum.share = good as f32 / sum.letters as f32;
        }
        sum
    }

    pub(crate) fn is_noise(&self) -> bool {
        // With few letters one lucky word would be enough.
        self.share < NOISE_BELOW || self.letters < 20 && self.share < 0.8
    }

    /// Worth trying the other directions? True for noise, and for text without frequent words.
    pub(crate) fn is_doubtful(&self) -> bool {
        self.letters < 20 || self.share < DOUBT_BELOW || self.frequent * 12 < self.words
    }

    /// Clearly better than another reading of the same page.
    pub(crate) fn beats(&self, other: &Self) -> bool {
        self.score > other.score.max(0) * 13 / 10 + 8
    }
}

fn has_plain_case(word: &str) -> bool {
    let mut letters = word.chars();
    let first_is_upper = letters.next().is_some_and(char::is_uppercase);
    let rest: Vec<char> = letters.collect();
    let lower = rest.iter().filter(|c| c.is_lowercase()).count();
    let upper = rest.iter().filter(|c| c.is_uppercase()).count();
    upper == 0 || (first_is_upper && lower == 0)
}

fn is_plausible(word: &str) -> bool {
    if word.chars().count() < 2 {
        return word.chars().all(|c| c.is_alphabetic() && c > '\u{2ff}');
    }
    word.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .all(|part| {
            if part.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
            if part.chars().all(char::is_alphabetic) {
                let short = part.len() < 5 && part.chars().all(|c| c.is_ascii_uppercase());
                let vowel = |c: char| !c.is_ascii() || "aeiouyAEIOUY".contains(c);
                return has_plain_case(part) && (short || part.chars().any(vowel));
            }
            // Codes such as A4 or AT483200.
            let digits = part.trim_start_matches(|c: char| c.is_ascii_uppercase());
            digits.len() < part.len() && digits.chars().all(|c| c.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_is_told_from_noise() {
        for text in [
            "Please read the text once more before we print the rest.",
            "MARKTHALLE NORD Kassenbon 0042 Brot 3,20 Milch 1,49 Summe 9,59 EUR 12.03.2026 17:42",
            "Item Quantity Price Paper A4 12 4.20 50.40",
            "\u{672c}\u{65e5}\u{306f} \u{6765}\u{3066}",
        ] {
            assert!(!Legibility::of(text).is_noise(), "{text}");
        }
        for text in [
            "",
            "o o 00 cn cn o 0 cn",
            "CD 0 -o 00 o c: 2. c: O o -o (D A) 0 o 3 0 c: 0: 0 0",
            "0 l I . , ' | - 1",
            "o a e y s o a",
            "\u{f6} c fco",
        ] {
            assert!(Legibility::of(text).is_noise(), "{text}");
        }
    }

    #[test]
    fn upside_down_text_is_doubted_and_loses() {
        let wrong = Legibility::of(
            "u110H equevq sn JO Ite wo.1J spaefioa pum EIOJ 11!M pue Buol s! aoull-uns 'Raanq uoqm",
        );
        let right = Legibility::of(
            "With kind regards from all of us, the summer is long and the work will wait for you",
        );
        assert!(wrong.is_doubtful());
        assert!(!right.is_doubtful());
        assert!(right.beats(&wrong) && !wrong.beats(&right));
        assert!(!right.beats(&right));
    }
}
