//! One answer to the question "are the capital letters of this word right, here?"
//!
//! A capital letter is there for one of two reasons. It belongs to the word, as in `Paris`,
//! `iPhone` and `NASA`, or it belongs to the place the word stands in: the start of a sentence, a
//! heading, a line set in capitals. Every rule that judges capitals asks this module, so that no
//! two of them can disagree.

use smallvec::SmallVec;

use crate::char_ext::CharExt;
use crate::spell::Dictionary;
use crate::{CharStringExt, Punctuation, Token, TokenKind};

/// Whether a sentence starts at a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SentenceStart {
    /// The word continues a sentence.
    No,
    /// A sentence may start here, and style guides or the writer decide. The word follows a
    /// colon, an ellipsis or an opening quote, or it opens a line that does not read as a
    /// sentence, such as a heading, a list item or a label.
    Maybe,
    /// A sentence starts here.
    Yes,
}

/// Whether the paragraph that starts at `tokens[start]` holds the punctuation that ends a
/// sentence. A line without any reads as a label, a list item or a title.
fn paragraph_is_punctuated(tokens: &[Token], start: usize) -> bool {
    tokens[start..]
        .iter()
        .take_while(|tok| !tok.kind.is_paragraph_break())
        .any(|tok| tok.kind.is_sentence_terminator())
}

/// Whether a sentence starts at the word `tokens[index]`.
pub fn sentence_start_at(tokens: &[Token], index: usize) -> SentenceStart {
    // An opening quote on the way back makes a capital possible, whatever lies before it.
    let mut at_least = SentenceStart::No;
    let mut passed_closing_quote = false;

    for i in (0..index).rev() {
        let found = match &tokens[i].kind {
            TokenKind::Space(_) | TokenKind::Newline(_) => continue,
            TokenKind::Punctuation(
                Punctuation::OpenRound | Punctuation::OpenSquare | Punctuation::OpenCurly,
            ) => continue,
            TokenKind::Punctuation(Punctuation::Quote(_)) => {
                let opening = i == 0
                    || matches!(
                        tokens[i - 1].kind,
                        TokenKind::Space(_) | TokenKind::Newline(_) | TokenKind::ParagraphBreak
                    );
                if opening {
                    at_least = SentenceStart::Maybe;
                } else {
                    passed_closing_quote = true;
                }
                continue;
            }
            TokenKind::Punctuation(Punctuation::Period) => SentenceStart::Yes,
            // `"Is it down?" she asked.` goes on after the quote.
            TokenKind::Punctuation(Punctuation::Bang | Punctuation::Question) => {
                if passed_closing_quote {
                    SentenceStart::Maybe
                } else {
                    SentenceStart::Yes
                }
            }
            TokenKind::Punctuation(Punctuation::Colon | Punctuation::Ellipsis)
            | TokenKind::HeadingStart => SentenceStart::Maybe,
            TokenKind::ParagraphBreak => {
                if paragraph_is_punctuated(tokens, i + 1) {
                    SentenceStart::Yes
                } else {
                    SentenceStart::Maybe
                }
            }
            _ => SentenceStart::No,
        };

        return found.max(at_least);
    }

    if paragraph_is_punctuated(tokens, 0) {
        SentenceStart::Yes
    } else {
        SentenceStart::Maybe
    }
}

/// Whether a token counts as an alphabetic word for heading capitalization.
pub fn is_heading_word(token: &Token, source: &[char]) -> bool {
    token.kind.is_word_like() && token.get_ch(source).iter().any(|c| c.is_alphabetic())
}

/// Whether the word `tokens[index]` is the first alphabetic word in a heading.
pub fn starts_heading(tokens: &[Token], source: &[char], index: usize) -> bool {
    tokens[..index]
        .iter()
        .rev()
        .find(|tok| {
            matches!(tok.kind, TokenKind::HeadingStart)
                || tok.kind.is_paragraph_break()
                || is_heading_word(tok, source)
        })
        .is_some_and(|tok| matches!(tok.kind, TokenKind::HeadingStart))
}

fn is_all_caps(word: &[char]) -> bool {
    word.iter().filter(|c| c.is_alphabetic()).count() > 1 && word.iter().all(|c| !c.is_lowercase())
}

/// Whether the word before or after `tokens[index]` is set in capitals, as on a title page.
pub fn has_all_caps_neighbor(tokens: &[Token], source: &[char], index: usize) -> bool {
    let all_caps = |tok: &Token| is_all_caps(tok.get_ch(source));

    let before = tokens[..index].iter().rev().find(|tok| tok.kind.is_word());
    let after = tokens[index + 1..].iter().find(|tok| tok.kind.is_word());

    before.is_some_and(all_caps) || after.is_some_and(all_caps)
}

/// `spelling` with its first letter as a capital.
pub fn raised(spelling: &[char]) -> Vec<char> {
    let mut out = spelling.to_vec();
    if let Some(first) = out.first_mut() {
        *first = first.to_uppercase().next().unwrap_or(*first);
    }
    out
}

fn starts_lowercase(spelling: &[char]) -> bool {
    spelling.first().is_some_and(|c| c.is_lowercase())
}

fn has_capital(spelling: &[char]) -> bool {
    spelling.iter().any(|c| c.is_uppercase())
}

/// The spellings a dictionary gives for a word, whatever capitals it was written with.
pub struct Spellings<'a, D: Dictionary + ?Sized> {
    dictionary: &'a D,
    spellings: SmallVec<[&'a [char]; 4]>,
}

/// What [`Spellings::judge`] makes of a written word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capitals {
    /// A spelling and the place the word stands in explain every capital.
    Right,
    /// No spelling explains the capitals. This is how the word should be written here.
    Wrong(Vec<char>, Why),
    /// No spelling explains the capitals, and several could have been meant.
    Unclear,
}

/// Why a word's capitals are wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The dictionary spells the word with other capitals.
    Spelling,
    /// The word is a name whose first letter is lowercase, such as `npm` or `iPhone`.
    LowercaseName,
    /// Such a name starts a sentence, and takes a capital there.
    SentenceStart,
    /// A second capital follows the first, as in `THe`.
    DoubleCapital,
}

/// How a name whose first letter is lowercase, such as `npm` or `iPhone`, starts a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameAtSentenceStart {
    /// As the dictionary spells it: `npm is installed.`
    AsSpelled,
    /// With a capital: `Npm is installed.`
    Capitalized,
    /// Either way. For rules that leave the choice to another rule.
    Either,
}

impl<'a, D: Dictionary + ?Sized> Spellings<'a, D> {
    /// Look up `written`, which must have the dictionary's apostrophes (see
    /// [`CharStringExt::normalized`]). `None` if the dictionary has no such word.
    pub fn of(written: &[char], dictionary: &'a D) -> Option<Self> {
        let mut spellings = SmallVec::new();
        for spelling in dictionary.get_correct_capitalizations_of(written) {
            if !spellings.contains(&spelling) {
                spellings.push(spelling);
            }
        }

        (!spellings.is_empty()).then_some(Self {
            dictionary,
            spellings,
        })
    }

    /// Whether `spelling` is a name whose lowercase first letter belongs to it, such as `npm`
    /// or `iPhone`, as opposed to an ordinary word, whose first letter yields to a sentence.
    ///
    /// A lowercase spelling is such a name when the dictionary marks it as a proper noun and
    /// does not list it with a capital as well. `moon` beside `Moon` is the ordinary word.
    fn keeps_lowercase_start(&self, spelling: &[char]) -> bool {
        if !starts_lowercase(spelling) {
            return false;
        }

        has_capital(spelling)
            || (self
                .dictionary
                .get_word_metadata_exact(spelling)
                .is_some_and(|metadata| metadata.is_proper_noun())
                && !self.spellings.contains(&raised(spelling).as_slice()))
    }

    /// Whether the capitals of `spelling` are fixed: it is a name, not an ordinary word.
    fn is_name(&self, spelling: &[char]) -> bool {
        has_capital(spelling) || self.keeps_lowercase_start(spelling)
    }

    /// The name that `written` is, if it is one whose lowercase first letter belongs to it,
    /// written as spelled or with a capital first letter, and nothing else.
    pub fn lowercase_name(&self, written: &[char]) -> Option<&'a [char]> {
        if self
            .spellings
            .iter()
            .any(|s| *s == written && !self.keeps_lowercase_start(s))
        {
            return None;
        }

        self.spellings
            .iter()
            .copied()
            .find(|s| self.keeps_lowercase_start(s) && (*s == written || raised(s) == written))
    }

    /// Judge the capitals of `written`. `sentence_start` and `in_capitals` are asked only when
    /// the answer depends on them.
    pub fn judge(
        &self,
        written: &[char],
        names: NameAtSentenceStart,
        sentence_start: impl Fn() -> SentenceStart,
        in_capitals: impl FnOnce() -> bool,
    ) -> Capitals {
        if let Some(name) = self.lowercase_name(written) {
            let as_spelled = name == written;

            let right = match names {
                NameAtSentenceStart::AsSpelled => as_spelled,
                NameAtSentenceStart::Either => as_spelled || sentence_start() != SentenceStart::No,
                NameAtSentenceStart::Capitalized => match sentence_start() {
                    SentenceStart::Yes => !as_spelled,
                    SentenceStart::Maybe => true,
                    SentenceStart::No => as_spelled,
                },
            };

            return match (right, as_spelled) {
                (true, _) => Capitals::Right,
                (false, true) => Capitals::Wrong(raised(name), Why::SentenceStart),
                (false, false) => Capitals::Wrong(name.to_vec(), Why::LowercaseName),
            };
        }

        if self.spellings.contains(&written) {
            return Capitals::Right;
        }

        for spelling in &self.spellings {
            // An ordinary word may take a capital for many reasons that need the meaning to
            // judge: a title, a term of art, a word used as a name. A second capital right
            // after the first is a slip of the shift key.
            if !self.is_name(spelling) {
                return if is_double_capital(written) {
                    Capitals::Wrong(raised(spelling), Why::DoubleCapital)
                } else {
                    Capitals::Right
                };
            }
        }

        // Only names are left, and a name is written in capitals where its line is.
        if is_all_caps(written) && in_capitals() {
            return Capitals::Right;
        }

        let mut nearest = self.nearest(written);
        let name = nearest.next();

        match (name, nearest.next()) {
            (Some((name, _)), None) => Capitals::Wrong(name.to_vec(), Why::Spelling),
            (Some((name, distance)), Some((_, next)))
                if distance < next && self.keeps_lowercase_start(name) =>
            {
                Capitals::Wrong(name.to_vec(), Why::LowercaseName)
            }
            _ => Capitals::Unclear,
        }
    }

    /// The spellings and how many of their letters are in another case than in `written`,
    /// nearest first.
    fn nearest(&self, written: &[char]) -> impl Iterator<Item = (&'a [char], usize)> {
        let mut by_distance: SmallVec<[(&'a [char], usize); 4]> = self
            .spellings
            .iter()
            .map(|s| (*s, s.iter().zip(written).filter(|(a, b)| a != b).count()))
            .collect();
        by_distance.sort_by_key(|(_, distance)| *distance);
        by_distance.into_iter()
    }
}

/// `THe`: two capitals, then lowercase.
fn is_double_capital(written: &[char]) -> bool {
    written.len() >= 3
        && written[0].is_uppercase()
        && written[1].is_uppercase()
        && written[2..].iter().all(|c| c.is_lowercase())
}

/// Judge the capitals of the word `tokens[index]`. `None` if the dictionary has no such word in
/// any capitals, which makes it a matter of spelling.
pub fn judge_word<D: Dictionary + ?Sized>(
    tokens: &[Token],
    source: &[char],
    index: usize,
    dictionary: &D,
    names: NameAtSentenceStart,
) -> Option<Capitals> {
    let written = tokens[index].get_ch(source).normalized();
    let written = written.as_ref();

    // Most words are written as the dictionary has them, and only a name at the start of a
    // sentence can be wrong that way.
    if dictionary.contains_exact_word(written)
        && (names != NameAtSentenceStart::Capitalized
            || !starts_lowercase(written)
            || sentence_start_at(tokens, index) != SentenceStart::Yes)
    {
        return Some(Capitals::Right);
    }

    let spellings = Spellings::of(written, dictionary)?;

    Some(spellings.judge(
        written,
        names,
        || sentence_start_at(tokens, index),
        || has_all_caps_neighbor(tokens, source, index),
    ))
}

/// How the word that starts `replacement` should be written if it starts a sentence, given
/// that the text it replaces did so with a capital. `None` if it is right as it is.
///
/// A rule that prefers `internet` to `Internet` means the word, not the sentence: the first
/// letter of a sentence is a capital whatever the word is. Only a name such as `npm` or
/// `iPhone` owns its first letter.
pub fn with_sentence_capital<D: Dictionary + ?Sized>(
    replacement: &[char],
    dictionary: &D,
    names: NameAtSentenceStart,
) -> Option<Vec<char>> {
    if !starts_lowercase(replacement) {
        return None;
    }

    let word_end = replacement
        .iter()
        .position(|c| !c.is_alphanumeric() && c.normalized() != '\'')
        .unwrap_or(replacement.len());
    let word = replacement[..word_end].normalized();

    let is_name = has_capital(&word)
        || Spellings::of(&word, dictionary).is_some_and(|s| s.lowercase_name(&word).is_some());

    if is_name && names != NameAtSentenceStart::Capitalized {
        return None;
    }

    Some(raised(replacement))
}
