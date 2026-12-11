use std::sync::{Arc, LazyLock};

use serde::Deserialize;

use crate::char_string::CharStringExt;

type Verb = (Vec<Vec<char>>, Vec<Vec<char>>, Vec<Vec<char>>);

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Cell {
    One(String),
    Many(Vec<String>),
}

impl Cell {
    fn into_char_vecs(self) -> Vec<Vec<char>> {
        match self {
            Cell::One(s) => vec![s.to_lowercase().chars().collect()],
            Cell::Many(v) => v
                .into_iter()
                .map(|s| s.to_lowercase().chars().collect())
                .collect(),
        }
    }
}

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

fn push_unique<'a>(out: &mut Vec<&'a [char]>, candidates: &'a [Vec<char>]) {
    for c in candidates {
        let slice = c.as_slice();
        if !out.iter().any(|existing| existing.eq_ch(slice)) {
            out.push(slice);
        }
    }
}

impl IrregularVerbs {
    pub fn new() -> Self {
        Self { verbs: vec![] }
    }

    pub fn from_json_file(json: &str) -> Result<Self, serde_json::Error> {
        let values: Vec<serde_json::Value> = serde_json::from_str(json)?;
        let mut verbs = Vec::new();

        for value in values {
            match value {
                serde_json::Value::Array(arr) if arr.len() == 3 => {
                    let mut iter = arr.into_iter();
                    if let (Some(l), Some(pt), Some(pp)) = (iter.next(), iter.next(), iter.next()) {
                        let l_cell: Cell = serde_json::from_value(l)?;
                        let pt_cell: Cell = serde_json::from_value(pt)?;
                        let pp_cell: Cell = serde_json::from_value(pp)?;
                        verbs.push((
                            l_cell.into_char_vecs(),
                            pt_cell.into_char_vecs(),
                            pp_cell.into_char_vecs(),
                        ));
                    }
                }
                serde_json::Value::String(_) => {}
                _ => {}
            }
        }

        Ok(Self { verbs })
    }

    pub fn curated() -> Arc<Self> {
        (*VERBS).clone()
    }

    pub fn get_past_participles_for_preterite(&self, preterite: &[char]) -> Vec<&[char]> {
        let mut out = Vec::new();
        for (_, pts, pps) in &self.verbs {
            if pts.iter().any(|pt| preterite.eq_ch(pt)) {
                push_unique(&mut out, pps);
            }
        }
        out
    }

    pub fn get_lemmas_for_preterite(&self, preterite: &[char]) -> Vec<&[char]> {
        let mut out = Vec::new();
        for (lemmas, pts, _) in &self.verbs {
            if pts.iter().any(|pt| preterite.eq_ch(pt)) {
                push_unique(&mut out, lemmas);
            }
        }
        out
    }

    pub fn get_preterites_for_lemma(&self, lemma: &[char]) -> Vec<&[char]> {
        let mut out = Vec::new();
        for (lemmas, pts, _) in &self.verbs {
            if lemmas.iter().any(|l| lemma.eq_ch(l)) {
                push_unique(&mut out, pts);
            }
        }
        out
    }

    pub fn get_past_participles_for_lemma(&self, lemma: &[char]) -> Vec<&[char]> {
        let mut out = Vec::new();
        for (lemmas, _, pps) in &self.verbs {
            if lemmas.iter().any(|l| lemma.eq_ch(l)) {
                push_unique(&mut out, pps);
            }
        }
        out
    }

    pub fn get_pasts_for_lemma(&self, lemma: &[char]) -> Vec<&[char]> {
        let mut out = Vec::new();
        for (lemmas, pts, pps) in &self.verbs {
            if lemmas.iter().any(|l| lemma.eq_ch(l)) {
                push_unique(&mut out, pts);
                push_unique(&mut out, pps);
            }
        }
        out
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
            IrregularVerbs::curated()
                .get_past_participles_for_preterite(&['a', 'r', 'o', 's', 'e']),
            vec![&['a', 'r', 'i', 's', 'e', 'n'][..]]
        );
    }

    #[test]
    fn can_find_irregular_past_participle_for_preterite_uppercase() {
        assert_eq!(
            IrregularVerbs::curated().get_past_participles_for_preterite(&['W', 'E', 'N', 'T']),
            vec![&['g', 'o', 'n', 'e'][..]]
        );
    }

    #[test]
    fn can_find_irregular_past_participle_same_as_past_tense() {
        assert_eq!(
            IrregularVerbs::curated()
                .get_past_participles_for_preterite(&['t', 'a', 'u', 'g', 'h', 't']),
            vec![&['t', 'a', 'u', 'g', 'h', 't'][..]]
        );
    }

    #[test]
    fn cant_find_regular_past_participle() {
        assert_eq!(
            IrregularVerbs::curated()
                .get_past_participles_for_preterite(&['w', 'a', 'l', 'k', 'e', 'd']),
            Vec::<&[char]>::new()
        );
    }

    #[test]
    fn cant_find_non_verb() {
        assert_eq!(
            IrregularVerbs::curated().get_past_participles_for_preterite(&['t', 'h', 'e']),
            Vec::<&[char]>::new()
        );
    }

    #[test]
    fn can_parse_multi_entry_cells() {
        let table = IrregularVerbs::from_json_file(
            r#"[
                ["prove", "proved", ["proven", "proved"]],
                ["hang", ["hung", "hanged"], ["hung", "hanged"]]
            ]"#,
        )
        .unwrap();

        assert_eq!(
            table.get_past_participles_for_lemma(&['p', 'r', 'o', 'v', 'e']),
            vec![
                &['p', 'r', 'o', 'v', 'e', 'n'][..],
                &['p', 'r', 'o', 'v', 'e', 'd'][..],
            ]
        );
        assert_eq!(
            table.get_lemmas_for_preterite(&['h', 'a', 'n', 'g', 'e', 'd']),
            vec![&['h', 'a', 'n', 'g'][..]]
        );
    }
}
