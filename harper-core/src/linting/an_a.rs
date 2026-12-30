use itertools::Itertools;

use crate::{
    CharStringExt, Dialect, Document, OrthFlags, TokenStringExt,
    indefinite_article::{InitialSound, starts_with_vowel},
    linting::{Lint, LintKind, Linter, Suggestion},
};

#[derive(Debug)]
pub struct AnA {
    dialect: Dialect,
}

impl AnA {
    pub fn new(dialect: Dialect) -> Self {
        Self { dialect }
    }
}

impl Linter for AnA {
    fn lint(&mut self, document: &Document) -> Vec<Lint> {
        let mut lints = Vec::new();

        for chunk in document.iter_chunks() {
            for (first_idx, second_idx) in chunk.iter_word_indices().tuple_windows() {
                // [`TokenKind::Unlintable`] might have semantic meaning.
                if chunk[first_idx..second_idx].iter_unlintables().count() > 0
                    || chunk[first_idx + 1..second_idx]
                        .iter_word_like_indices()
                        .count()
                        > 0
                {
                    continue;
                }

                let first = &chunk[first_idx];
                let second = &chunk[second_idx];

                let chars_first = document.get_span_content(&first.span);
                let chars_second = document.get_span_content(&second.span);
                // Break the second word on hyphens for this lint.
                // Example: "An ML-based" is an acceptable noun phrase.
                let chars_second = chars_second
                    .split(|c| !c.is_alphanumeric())
                    .next()
                    .unwrap_or(chars_second);

                // Capital letter 'A' might be a test grade rather than an article
                if chars_first == ['A'] {
                    // Check for range of test grades starting with "A-"
                    if second_idx == first_idx + 2
                        && chunk[first_idx + 1].kind.is_hyphen()
                        && ('B'..='F').contains(&chars_second[0])
                    {
                        continue;
                    }

                    // Check for an indefinite article before: "an A" or "a A"
                    if let Some(prev) = document.get_next_word_from_offset(first_idx, -1)
                        && prev
                            .get_ch(document.get_source())
                            .eq_any_ignore_ascii_case_chars(&[&['a'], &['a', 'n']])
                    {
                        continue;
                    }
                }

                let is_a_an = match chars_first {
                    ['a'] => Some(true),
                    ['A'] => Some(true),
                    ['a', 'n'] => Some(false),
                    ['A', 'n'] => Some(false),
                    _ => None,
                };

                let Some(a_an) = is_a_an else {
                    continue;
                };

                // An all-caps token whose entry licenses a lowercase spelling but no
                // all-caps one is an ordinary word written for emphasis ("a FREE event"),
                // not an initialism. Read it as the lowercase word. Entries that do
                // license all-caps (`LAN`, `NAT`, `MA`) keep the initialism handling, as
                // do Roman numerals, which are numbers rather than words.
                let lowered;
                let chars_second = match second.kind.as_word() {
                    Some(Some(meta))
                        if chars_second.len() > 1
                            && chars_second
                                .iter()
                                .all(|c| !c.is_alphabetic() || c.is_uppercase())
                            && meta.orth_info.contains(OrthFlags::LOWERCASE)
                            && !meta.orth_info.contains(OrthFlags::ALLCAPS)
                            && !meta.orth_info.contains(OrthFlags::ROMAN_NUMERALS) =>
                    {
                        lowered = chars_second.to_lower();
                        lowered.as_ref()
                    }
                    _ => chars_second,
                };

                let should_be_a_an = match starts_with_vowel(chars_second, self.dialect)
                    .expect("No empty word tokens")
                {
                    InitialSound::Vowel => false,
                    InitialSound::Consonant => true,
                    InitialSound::Either => return lints,
                };

                if a_an != should_be_a_an {
                    let replacement = match a_an {
                        true => vec!['a', 'n'],
                        false => vec!['a'],
                    };

                    lints.push(Lint {
                        span: first.span,
                        lint_kind: LintKind::Miscellaneous,
                        suggestions: vec![Suggestion::replace_with_match_case(
                            replacement,
                            chars_first,
                        )],
                        message: "Incorrect indefinite article.".to_owned(),
                        priority: 31,
                    })
                }
            }
        }

        lints
    }

    fn description(&self) -> &'static str {
        "A rule that looks for incorrect indefinite articles. For example, `this is an mule` would be flagged as incorrect."
    }
}

#[cfg(test)]
mod tests {
    use super::AnA;
    use crate::{
        Dialect,
        linting::tests::{assert_lint_count, assert_no_lints, assert_suggestion_result},
    };

    #[test]
    fn detects_html_as_vowel() {
        assert_lint_count("Here is a HTML document.", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn detects_llm_as_vowel() {
        assert_lint_count("Here is a LLM document.", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn detects_llm_hyphen_as_vowel() {
        assert_lint_count(
            "Here is a LLM-based system.",
            AnA::new(Dialect::American),
            1,
        );
    }

    #[test]
    fn detects_euler_as_vowel() {
        assert_no_lints("This is an Euler brick.", AnA::new(Dialect::American));
        assert_no_lints(
            "The graph has an Eulerian tour.",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn capitalized_fourier() {
        assert_no_lints(
            "Then, perform a Fourier transform.",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn once_over() {
        assert_no_lints("give this a once-over.", AnA::new(Dialect::American));
    }

    #[test]
    fn issue_196() {
        assert_no_lints(
            "This is formatted as an `ext4` file system.",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn allows_lowercase_vowels() {
        assert_no_lints("not an error", AnA::new(Dialect::American));
    }

    #[test]
    fn allows_lowercase_consonants() {
        assert_no_lints("not a crash", AnA::new(Dialect::American));
    }

    #[test]
    fn disallows_lowercase_vowels() {
        assert_lint_count("not a error", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn disallows_lowercase_consonants() {
        assert_lint_count("not an crash", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn allows_uppercase_vowels() {
        assert_no_lints("not an Error", AnA::new(Dialect::American));
    }

    #[test]
    fn allows_uppercase_consonants() {
        assert_no_lints("not a Crash", AnA::new(Dialect::American));
    }

    #[test]
    fn disallows_uppercase_vowels() {
        assert_lint_count("not a Error", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn disallows_uppercase_consonants() {
        assert_lint_count("not an Crash", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn disallows_a_interface() {
        assert_lint_count(
            "A interface for an object that can perform linting actions.",
            AnA::new(Dialect::American),
            1,
        );
    }

    #[test]
    fn allow_issue_751() {
        assert_no_lints("He got a 52% approval rating.", AnA::new(Dialect::American));
    }

    #[test]
    fn allow_an_mp_and_an_mp3() {
        assert_no_lints("an MP and an MP3?", AnA::new(Dialect::American));
    }

    #[test]
    fn allow_an_lowercase_mp3() {
        assert_no_lints("an mp3 file", AnA::new(Dialect::American));
    }

    #[test]
    fn disallow_a_mp_and_a_mp3() {
        assert_lint_count("a MP and a MP3?", AnA::new(Dialect::American), 2);
    }

    #[test]
    fn disallow_a_lowercase_mp3() {
        assert_lint_count("a mp3 file", AnA::new(Dialect::American), 1);
    }

    #[test]
    fn recognize_acronyms() {
        // a
        assert_no_lints("using a MAC address", AnA::new(Dialect::American));
        assert_no_lints("a NASA spacecraft", AnA::new(Dialect::American));
        assert_no_lints("a NAT", AnA::new(Dialect::American));
        assert_no_lints("a REST API", AnA::new(Dialect::American));
        assert_no_lints("a LIBERO", AnA::new(Dialect::American));
        assert_no_lints("a README", AnA::new(Dialect::American));
        assert_no_lints("a LAN", AnA::new(Dialect::American));

        // an
        assert_no_lints("an RA message", AnA::new(Dialect::American));
        assert_no_lints("an SI unit", AnA::new(Dialect::American));
        assert_no_lints(
            "he is an MA of both Oxford and Cambridge",
            AnA::new(Dialect::American),
        );
        assert_no_lints("in an FA Cup 6th Round match", AnA::new(Dialect::American));
        assert_lint_count("a AM transmitter", AnA::new(Dialect::American), 1);
    }

    /// Issue #3921: an all-caps token whose entry has no all-caps spelling of its
    /// own is an ordinary word written for emphasis, not an initialism.
    #[test]
    fn reads_emphasis_caps_as_words() {
        assert_no_lints("a FREE event", AnA::new(Dialect::American));
        assert_no_lints(
            "James Bond deals with a SPECTRE agent",
            AnA::new(Dialect::American),
        );
        assert_no_lints("a FLASH based filing system", AnA::new(Dialect::American));
        assert_no_lints("a SYN flood attack", AnA::new(Dialect::American));
        assert_no_lints("a STUN server", AnA::new(Dialect::American));
    }

    /// The same guard must not swallow initialisms whose entries do license an
    /// all-caps spelling, nor Roman numerals, which are numbers rather than words.
    #[test]
    fn keeps_initialisms_and_roman_numerals() {
        assert_no_lints("an SSH tunnel", AnA::new(Dialect::American));
        assert_no_lints("an FTP server", AnA::new(Dialect::American));
        assert_no_lints("an FTPS connection", AnA::new(Dialect::American));
        assert_no_lints("an FPS multiplayer game", AnA::new(Dialect::American));
        assert_no_lints("an MPG figure", AnA::new(Dialect::American));
        assert_no_lints("an ML research project", AnA::new(Dialect::American));
        assert_no_lints("an XVI century painting", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_misrecognize_as_acronym() {
        assert_no_lints("a UPD connection", AnA::new(Dialect::American));
        assert_no_lints("a UPB device", AnA::new(Dialect::American));
        assert_no_lints("a UPS or power device", AnA::new(Dialect::American));
        assert_no_lints("a USB 2.0 port", AnA::new(Dialect::American));
        assert_no_lints("an HEVC HLS stream", AnA::new(Dialect::American));
    }

    #[test]
    fn a_udev() {
        assert_no_lints("a udev rule", AnA::new(Dialect::American));
    }

    #[test]
    fn an_mdns() {
        assert_no_lints("an mDNS tool", AnA::new(Dialect::American));
    }

    #[test]
    fn an_rflink() {
        assert_no_lints("an RFLink device", AnA::new(Dialect::American));
    }

    #[test]
    fn an_ffmpeg() {
        assert_no_lints(
            "an FFmpeg-compatible input file",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn a_honey() {
        assert_no_lints("a Honeywell alarm panel", AnA::new(Dialect::American));
    }

    #[test]
    fn an_onedrive() {
        assert_no_lints("a OneDrive folder", AnA::new(Dialect::American));
    }

    #[test]
    fn a_ubiquiti() {
        assert_no_lints(
            "a Ubiquiti UniFi Network application",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn an_honest() {
        assert_no_lints("an honest mistake", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_flag_an_herb_for_american() {
        assert_no_lints("an herb", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_flag_a_herb_for_british() {
        assert_no_lints("a herb", AnA::new(Dialect::British));
    }

    #[test]
    fn correct_an_herb_for_australian() {
        assert_suggestion_result("an herb", AnA::new(Dialect::Australian), "a herb");
    }

    #[test]
    fn correct_a_herb_for_canadian() {
        assert_suggestion_result("a herb", AnA::new(Dialect::Canadian), "an herb");
    }

    #[test]
    fn dont_flag_a_sql() {
        assert_no_lints("a SQL query", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_flag_an_sql() {
        assert_no_lints("an SQL query", AnA::new(Dialect::Australian));
    }

    #[test]
    fn allow_an_and_a_for_led_2550() {
        assert_no_lints("an LED", AnA::new(Dialect::American));
        assert_no_lints("a LED", AnA::new(Dialect::American));
    }

    #[test]
    fn allow_a_and_an_for_url() {
        assert_no_lints(
            "I pronounce URL as 'yoo-are-ell' so for me it's 'a URL'",
            AnA::new(Dialect::American),
        );
        assert_no_lints(
            "But some people pronounce it like 'earl' so for them it's 'an URL'",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn dont_flag_a_f_grading_scale_3715() {
        assert_no_lints("an A-F grading scale", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_flag_is_80_an_a_3715() {
        assert_no_lints("Is 80 an A in Malaysia?", AnA::new(Dialect::American));
    }

    #[test]
    fn dont_flag_an_npm_4139() {
        assert_no_lints(
            "Why lib/ or light-base/ alone forces an npm bump",
            AnA::new(Dialect::American),
        );
    }

    #[test]
    fn correct_a_npm_4139() {
        assert_suggestion_result(
            "Why lib/ or light-base/ alone forces a npm bump",
            AnA::new(Dialect::American),
            "Why lib/ or light-base/ alone forces an npm bump",
        );
    }
}
