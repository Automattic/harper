use crate::{
    CharStringExt, Token,
    expr::{Expr, FirstMatchOf, SequenceExpr},
    linting::{ExprLinter, Lint, LintKind, Suggestion, expr_linter::Chunk},
    patterns::Word,
    token_string_ext::TokenStringExt,
};

enum Flag {
    /// Some acronyms should only be matched when all caps, like "PIN"
    AllCapsOnly,
    /// Some acronyms should not be pluralized, like "USD"
    DontPluralizeAcronym,
    /// No special flags
    None,
}
use Flag::*;

// (acronym, first_words, last_word)
const ACRONYMS: &[(&str, &[&str], &str, Flag)] = &[
    (
        "ATM",
        &["automated teller", "automatic teller"],
        "machine",
        None,
    ),
    ("BWT", &["Burrows-Wheeler"], "transform", None),
    ("FFT", &["Fast Fourier"], "transform", None),
    ("GOP", &["Grand Old"], "Party", None),
    ("GUI", &["graphical user"], "interface", None),
    ("ISBN", &["International Standard Book"], "Number", None),
    ("LCD", &["liquid crystal"], "display", None),
    ("LLM", &["large language"], "model", None),
    ("PCB", &["printed circuit"], "board", None),
    // Note: "pin number" (not capitalized) is used to refer to GPIO pins etc.
    ("PIN", &["personal identification"], "number", AllCapsOnly),
    (
        "TUI",
        &["text-based user", "terminal user"],
        "interface",
        None,
    ),
    ("UI", &["user"], "interface", None),
    ("USD", &["US"], "dollars", DontPluralizeAcronym),
    ("VIN", &["vehicle identification"], "number", None),
];

pub struct RedundantAcronyms {
    expr: FirstMatchOf,
}

impl Default for RedundantAcronyms {
    fn default() -> Self {
        let exprs: Vec<Box<dyn Expr>> = ACRONYMS
            .iter()
            .map(|&(acronym, _, last_str, _)| {
                let last_string = last_str.to_string();
                Box::new(SequenceExpr::aco(acronym).t_ws().then_any_of([
                    Box::new(Word::new(last_str)) as Box<dyn Expr>,
                    Box::new(move |t: &Token, src: &[char]| {
                        t.get_ch(src).eq_str(&format!("{last_string}s"))
                    }),
                ])) as Box<dyn Expr>
            })
            .collect();

        Self {
            expr: FirstMatchOf::new(exprs),
        }
    }
}

impl ExprLinter for RedundantAcronyms {
    type Unit = Chunk;

    fn expr(&self) -> &dyn Expr {
        &self.expr
    }

    fn match_to_lint(&self, toks: &[Token], src: &[char]) -> Option<Lint> {
        let last_word_span = toks.last()?.span;
        let last_word_chars = last_word_span.get_content(src);
        let acronym_str = toks.first()?.get_str(src);

        let (_, middle_words, last_word, flag) = ACRONYMS
            .iter()
            .find(|(a, _, _, _)| (*a).eq_ignore_ascii_case(&acronym_str))?;

        // Skip if AllCapsOnly flag is set and acronym is not all caps
        if matches!(flag, AllCapsOnly) && !acronym_str.chars().all(|c| c.is_ascii_uppercase()) {
            return Option::None;
        }

        let is_all_caps = last_word_chars
            .iter()
            .all(|c| c.is_ascii_alphabetic() && c.is_ascii_uppercase());

        let plural_ending = if matches!(flag, DontPluralizeAcronym) {
            String::new()
        } else {
            last_word_chars
                .last()
                .filter(|&&c| c.eq_ignore_ascii_case(&'s'))
                .map(|c| c.to_string())
                .unwrap_or_default()
        };

        let suggestions: Vec<Suggestion> = std::iter::once(Suggestion::ReplaceWith(
            format!("{acronym_str}{plural_ending}").chars().collect(),
        ))
        .chain(middle_words.iter().map(|mw| {
            let (middle_words, last_word) = if is_all_caps {
                (mw.to_ascii_uppercase(), last_word.to_ascii_uppercase())
            } else {
                (mw.to_string(), last_word.to_string())
            };
            Suggestion::ReplaceWith(
                format!("{middle_words} {}{plural_ending}", last_word)
                    .chars()
                    .collect(),
            )
        }))
        .collect();

        Some(Lint {
            span: toks.span()?,
            lint_kind: LintKind::Redundancy,
            suggestions,
            message: "The acronym's last letter already stands for the last word. Use just the acronym or the full phrase.".to_owned(),
            ..Default::default()
        })
    }

    fn description(&self) -> &str {
        "Identifies redundant acronyms where the last word repeats the last letter's meaning (e.g., `ATM machine` → `ATM` or `automated teller machine`)."
    }
}

#[cfg(test)]
mod tests {
    use super::RedundantAcronyms;
    use crate::linting::tests::{assert_good_and_bad_suggestions, assert_no_lints};

    #[test]
    fn test_made_up() {
        assert_good_and_bad_suggestions(
            "I forgot my PIN number!",
            RedundantAcronyms::default(),
            &[
                "I forgot my PIN!",
                "I forgot my personal identification number!",
            ],
            &[],
        );
    }

    #[test]
    fn test_all_caps_singular() {
        assert_good_and_bad_suggestions(
            "CAN TWO CARS HAVE THE SAME VIN NUMBER?",
            RedundantAcronyms::default(),
            &[
                "CAN TWO CARS HAVE THE SAME VIN?",
                "CAN TWO CARS HAVE THE SAME VEHICLE IDENTIFICATION NUMBER?",
            ],
            &[],
        );
    }

    #[test]
    fn test_all_caps_plural() {
        assert_good_and_bad_suggestions(
            "THESE ATM MACHINES ALL HAVE HIGH FEES!",
            RedundantAcronyms::default(),
            &[
                "THESE ATMS ALL HAVE HIGH FEES!",
                "THESE AUTOMATED TELLER MACHINES ALL HAVE HIGH FEES!",
            ],
            &[],
        );
    }

    #[test]
    fn test_all_lowercase_singular() {
        assert_good_and_bad_suggestions(
            "the atm machine at my card",
            RedundantAcronyms::default(),
            &[
                "the atm at my card",
                "the automated teller machine at my card",
            ],
            &[],
        );
    }

    #[test]
    fn test_all_lowercase_plural() {
        assert_good_and_bad_suggestions(
            "gui interfaces were sooo trendy in 1984!",
            RedundantAcronyms::default(),
            &[
                "guis were sooo trendy in 1984!",
                "graphical user interfaces were sooo trendy in 1984!",
            ],
            &[],
        );
    }

    #[test]
    fn correct_atm_machine() {
        assert_good_and_bad_suggestions(
            "Developed an ATM machine application for Raspberry Pi",
            RedundantAcronyms::default(),
            &[
                "Developed an ATM application for Raspberry Pi",
                "Developed an automatic teller machine application for Raspberry Pi",
                "Developed an automated teller machine application for Raspberry Pi",
            ],
            &[],
        );
    }

    #[test]
    fn correct_atm_machines() {
        assert_good_and_bad_suggestions(
            "ATM machines allow 4 or 6 digit PIN codes",
            RedundantAcronyms::default(),
            &[
                "ATMs allow 4 or 6 digit PIN codes",
                "automated teller machines allow 4 or 6 digit PIN codes",
                "automatic teller machines allow 4 or 6 digit PIN codes",
            ],
            &[],
        );
    }

    #[test]
    fn correct_gui_interface() {
        assert_good_and_bad_suggestions(
            "This project develops using java language with GUI interface.",
            RedundantAcronyms::default(),
            &[
                "This project develops using java language with GUI.",
                "This project develops using java language with graphical user interface.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_gui_interfaces() {
        assert_good_and_bad_suggestions(
            "In non-crafting GUI interfaces, such as a mod's own recipe tree, the shortcut key cannot be used to view item usage or crafting methods.",
            RedundantAcronyms::default(),
            &[
                "In non-crafting GUIs, such as a mod's own recipe tree, the shortcut key cannot be used to view item usage or crafting methods.",
                "In non-crafting graphical user interfaces, such as a mod's own recipe tree, the shortcut key cannot be used to view item usage or crafting methods.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_lcd_display() {
        assert_good_and_bad_suggestions(
            "This function accepts I2C shield address for LCD display, number of columns, rows and dot size",
            RedundantAcronyms::default(),
            &[
                "This function accepts I2C shield address for LCD, number of columns, rows and dot size",
                "This function accepts I2C shield address for liquid crystal display, number of columns, rows and dot size",
            ],
            &[],
        );
    }

    #[test]
    fn correct_lcd_displays() {
        assert_good_and_bad_suggestions(
            "ScreenUi makes it easy to build simple or complex character based user interfaces on small LCD displays like those commonly used with Arduinos.",
            RedundantAcronyms::default(),
            &[
                "ScreenUi makes it easy to build simple or complex character based user interfaces on small LCDs like those commonly used with Arduinos.",
                "ScreenUi makes it easy to build simple or complex character based user interfaces on small liquid crystal displays like those commonly used with Arduinos.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_pin_numbers_caps() {
        assert_good_and_bad_suggestions(
            "Randomly generating PIN numbers for ATM access.",
            RedundantAcronyms::default(),
            &[
                "Randomly generating PINs for ATM access.",
                "Randomly generating personal identification numbers for ATM access.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_pin_number_all_caps() {
        assert_good_and_bad_suggestions(
            "DON'T LET ANYONE SEE YOUR PIN NUMBER",
            RedundantAcronyms::default(),
            &[
                "DON'T LET ANYONE SEE YOUR PIN",
                "DON'T LET ANYONE SEE YOUR PERSONAL IDENTIFICATION NUMBER",
            ],
            &[],
        );
    }

    #[test]
    fn dont_correct_pin_number_lowercase() {
        assert_no_lints(
            "GPIO 26 (pin 37) on the Pi4 is mapped to pin nummer GPIO 425 on the pi5",
            RedundantAcronyms::default(),
        );
    }

    #[test]
    fn dont_correct_pin_number_titlecase() {
        assert_no_lints(
            "Pin Number Match Project in Javascript.",
            RedundantAcronyms::default(),
        )
    }

    #[test]
    fn correct_tui_interface() {
        assert_good_and_bad_suggestions(
            "Could a history search TUI interface be added for xonsh?",
            RedundantAcronyms::default(),
            &[
                "Could a history search TUI be added for xonsh?",
                "Could a history search text-based user interface be added for xonsh?",
                "Could a history search terminal user interface be added for xonsh?",
            ],
            &[],
        );
    }

    #[test]
    fn correct_ui_interface() {
        assert_good_and_bad_suggestions(
            "call ESPUI.begin(\"Some Title\"); to start the UI interface",
            RedundantAcronyms::default(),
            &[
                "call ESPUI.begin(\"Some Title\"); to start the UI",
                "call ESPUI.begin(\"Some Title\"); to start the user interface",
            ],
            &[],
        );
    }

    #[test]
    fn correct_vin_numbers() {
        assert_good_and_bad_suggestions(
            "That was actually accurate in decoding the VIN numbers but it costed me a 1000 USD.",
            RedundantAcronyms::default(),
            &[
                "That was actually accurate in decoding the VINs but it costed me a 1000 USD.",
                "That was actually accurate in decoding the vehicle identification numbers but it costed me a 1000 USD.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_vin_number() {
        assert_good_and_bad_suggestions(
            "we have implemented verification algorithms, which ensure that VIN number received is correct",
            RedundantAcronyms::default(),
            &[
                "we have implemented verification algorithms, which ensure that VIN received is correct",
                "we have implemented verification algorithms, which ensure that vehicle identification number received is correct",
            ],
            &[],
        );
    }

    #[test]
    fn correct_gop_party() {
        assert_good_and_bad_suggestions(
            "If it wasnt for bribery and blackmail there wouldnt be  a GOP party",
            RedundantAcronyms::default(),
            &[
                "If it wasnt for bribery and blackmail there wouldnt be  a Grand Old Party",
                "If it wasnt for bribery and blackmail there wouldnt be  a GOP",
            ],
            &[],
        );
    }

    #[test]
    fn correct_llm_model() {
        assert_good_and_bad_suggestions(
            "They end up attributing a lot of what they're doing to the capabilities of the LLM model.",
            RedundantAcronyms::default(),
            &[
                "They end up attributing a lot of what they're doing to the capabilities of the LLM.",
                "They end up attributing a lot of what they're doing to the capabilities of the large language model.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_llm_models() {
        assert_good_and_bad_suggestions(
            "Ollama is an open-source tool for running LLM models locally.",
            RedundantAcronyms::default(),
            &[
                "Ollama is an open-source tool for running LLMs locally.",
                "Ollama is an open-source tool for running large language models locally.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_usd() {
        assert_good_and_bad_suggestions(
            "And because I didn't have USD dollars, I used zip ties [music] instead of a proper microonal bass.",
            RedundantAcronyms::default(),
            &[
                "And because I didn't have US dollars, I used zip ties [music] instead of a proper microonal bass.",
                "And because I didn't have USD, I used zip ties [music] instead of a proper microonal bass.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_pcb_board() {
        assert_good_and_bad_suggestions(
            "The PCB board is based on an STM32F microcontroller.",
            RedundantAcronyms::default(),
            &[
                "The PCB is based on an STM32F microcontroller.",
                "The printed circuit board is based on an STM32F microcontroller.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_pcb_boards() {
        assert_good_and_bad_suggestions(
            "course project aimed to classify PCB boards as defect or non-defect - ChethanaVaisali/PCB_Classification.",
            RedundantAcronyms::default(),
            &[
                "course project aimed to classify PCBs as defect or non-defect - ChethanaVaisali/PCB_Classification.",
                "course project aimed to classify printed circuit boards as defect or non-defect - ChethanaVaisali/PCB_Classification.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_bwt_transform() {
        assert_good_and_bad_suggestions(
            "TSuffix Arrays: It turns out the way we generated the BWT transform above was quite inefficient.",
            RedundantAcronyms::default(),
            &[
                "TSuffix Arrays: It turns out the way we generated the BWT above was quite inefficient.",
                "TSuffix Arrays: It turns out the way we generated the Burrows-Wheeler transform above was quite inefficient.",
            ],
            &[],
        );
    }

    #[test]
    fn correct_fft_transform() {
        assert_good_and_bad_suggestions(
            "In fact, the FFT transform does not have to process functions of equally spaced time samples",
            RedundantAcronyms::default(),
            &[
                "In fact, the FFT does not have to process functions of equally spaced time samples",
                "In fact, the Fast Fourier transform does not have to process functions of equally spaced time samples",
            ],
            &[],
        );
    }

    #[test]
    fn correct_isbn_number() {
        assert_good_and_bad_suggestions(
            "Click on any one of them and you can see its ISBN number, how many libraries have copies of it, and whether you can find it on Anna's Archive.",
            RedundantAcronyms::default(),
            &[
                "Click on any one of them and you can see its ISBN, how many libraries have copies of it, and whether you can find it on Anna's Archive.",
                "Click on any one of them and you can see its International Standard Book Number, how many libraries have copies of it, and whether you can find it on Anna's Archive.",
            ],
            &[],
        );
    }
}
