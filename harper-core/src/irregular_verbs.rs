use std::sync::{Arc, LazyLock};

use serde::Deserialize;

use crate::char_string::CharStringExt;

type Verb = (Vec<char>, Vec<char>, Vec<char>);

#[derive(Debug, Deserialize)]
pub struct IrregularVerbs {
    verbs: Vec<Verb>,
}

/// The uncached function that is used to produce the original copy of the
/// irregular verb table.
fn uncached_inner_new() -> Arc<IrregularVerbs> {
    IrregularVerbs::from_json_file(include_str!("../irregular_verbs.json"))
        .map(Arc::new)
        .unwrap_or_else(|e| panic!("Failed to load irregular verb table: {}", e))
}

static VERBS: LazyLock<Arc<IrregularVerbs>> = LazyLock::new(uncached_inner_new);

impl IrregularVerbs {
    pub fn new() -> Self {
        Self { verbs: vec![] }
    }

    pub fn from_json_file(json: &str) -> Result<Self, serde_json::Error> {
        // Deserialize into Vec<serde_json::Value> to handle mixed types
        let values: Vec<serde_json::Value> =
            serde_json::from_str(json).expect("Failed to parse irregular verbs JSON");

        let mut verbs = Vec::new();

        for value in values {
            match value {
                serde_json::Value::Array(arr) if arr.len() == 3 => {
                    // Handle array of 3 strings
                    if let (Some(lemma), Some(preterite), Some(past_participle)) =
                        (arr[0].as_str(), arr[1].as_str(), arr[2].as_str())
                    {
                        verbs.push((
                            lemma.chars().collect(),
                            preterite.chars().collect(),
                            past_participle.chars().collect(),
                        ));
                    }
                }
                // Strings are used for comments to guide contributors editing the file
                serde_json::Value::String(_) => {}
                _ => {}
            }
        }

        Ok(Self { verbs })
    }

    pub fn curated() -> Arc<Self> {
        (*VERBS).clone()
    }

    pub fn get_past_participle_for_preterite(&self, preterite: &[char]) -> Option<&[char]> {
        self.verbs
            .iter()
            .find(|(_, pt, _)| preterite.eq_ch(pt))
            .map(|(_, _, pp)| pp.as_slice())
    }

    pub fn get_lemma_for_preterite(&self, preterite: &[char]) -> Option<&[char]> {
        self.verbs
            .iter()
            .find(|(_, pt, _)| preterite.eq_ch(pt))
            .map(|(lemma, _, _)| lemma.as_slice())
    }

    pub fn get_preterite_for_lemma(&self, lemma: &[char]) -> Option<&[char]> {
        self.verbs
            .iter()
            .find(|(l, _, _)| lemma.eq_ch(l))
            .map(|(_, pt, _)| pt.as_slice())
    }

    pub fn get_past_participle_for_lemma(&self, lemma: &[char]) -> Option<&[char]> {
        self.verbs
            .iter()
            .find(|(l, _, _)| lemma.eq_ch(l))
            .map(|(_, _, pp)| pp.as_slice())
    }

    pub fn get_pasts_for_lemma(&self, lemma: &[char]) -> Option<(&[char], &[char])> {
        self.verbs
            .iter()
            .find(|(l, _, _)| lemma.eq_ch(l))
            .map(|(_, pt, pp)| (pt.as_slice(), pp.as_slice()))
    }
}

impl Default for IrregularVerbs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn can_find_irregular_past_participle_for_preterite_lowercase() {
        assert_eq!(
            IrregularVerbs::curated().get_past_participle_for_preterite(&['a', 'r', 'o', 's', 'e']),
            Some(&['a', 'r', 'i', 's', 'e', 'n'][..])
        );
    }

    #[test]
    fn can_find_irregular_past_participle_for_preterite_uppercase() {
        assert_eq!(
            IrregularVerbs::curated().get_past_participle_for_preterite(&['W', 'E', 'N', 'T']),
            Some(&['g', 'o', 'n', 'e'][..])
        );
    }

    #[test]
    fn can_find_irregular_past_participle_same_as_past_tense() {
        assert_eq!(
            IrregularVerbs::curated()
                .get_past_participle_for_preterite(&['t', 'a', 'u', 'g', 'h', 't']),
            Some(&['t', 'a', 'u', 'g', 'h', 't'][..])
        );
    }

    #[test]
    fn cant_find_regular_past_participle() {
        assert_eq!(
            IrregularVerbs::curated()
                .get_past_participle_for_preterite(&['w', 'a', 'l', 'k', 'e', 'd']),
            None
        );
    }

    #[test]
    fn cant_find_non_verb() {
        assert_eq!(
            IrregularVerbs::curated().get_past_participle_for_preterite(&['t', 'h', 'e']),
            None
        );
    }
}
