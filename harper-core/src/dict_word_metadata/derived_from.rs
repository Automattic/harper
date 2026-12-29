use std::{
    collections::{BTreeSet, btree_set},
    iter::Extend,
};

use serde::{Deserialize, Serialize};

use crate::spell::CanonicalWordId;

/// A container for storing word IDs that a word is considered to be derived from.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct DerivedFrom(Storage);

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
enum Storage {
    #[default]
    None,
    One(CanonicalWordId),
    Many(BTreeSet<CanonicalWordId>),
}

impl DerivedFrom {
    /// Insert another word ID, if it's not already contained.
    ///
    /// If it is already contained, it's quietly ignored.
    pub fn insert(&mut self, id: CanonicalWordId) {
        match &mut self.0 {
            Storage::None => {
                self.0 = Storage::One(id);
            }
            Storage::One(single_id) => {
                if id != *single_id {
                    self.0 = Storage::Many(BTreeSet::from([*single_id, id]));
                }
            }
            Storage::Many(set) => {
                set.insert(id);
            }
        }
    }

    /// Is the list empty? In other words, Does this word have no known words it's derived from?
    pub fn is_empty(&self) -> bool {
        matches!(self.0, Storage::None)
    }

    /// Is the list empty? In other words, Does this word have no known words it's derived from?
    /// This is identical to `is_empty`. It's only here for backward-compatibility.
    pub fn is_none(&self) -> bool {
        self.is_empty()
    }

    /// Is this word derived from the word represented by `id`?
    pub fn contains(&self, id: CanonicalWordId) -> bool {
        match &self.0 {
            Storage::None => false,
            Storage::One(single_id) => id == *single_id,
            Storage::Many(set) => set.contains(&id),
        }
    }

    /// Create a new `DerivedFrom` containing a single initial word ID.
    pub fn from_canonical_word_id(word_id: CanonicalWordId) -> Self {
        Self(Storage::One(word_id))
    }

    /// Get an iterator of the contained [`CanonicalWordId`].
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &CanonicalWordId> + Clone {
        let (one, many) = match &self.0 {
            Storage::None => (None, btree_set::Iter::default()),
            Storage::One(id) => (Some(id), btree_set::Iter::default()),
            Storage::Many(set) => (None, set.iter()),
        };
        one.into_iter().chain(many)
    }
}

impl Ord for DerivedFrom {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.iter().cmp(other.iter())
    }
}

impl PartialOrd for DerivedFrom {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Extend<CanonicalWordId> for DerivedFrom {
    fn extend<T: IntoIterator<Item = CanonicalWordId>>(&mut self, iter: T) {
        // The set just calls insert in a loop so there's no bulk operation to unlock.
        for id in iter {
            self.insert(id);
        }
    }
}

impl<'a> Extend<&'a CanonicalWordId> for DerivedFrom {
    fn extend<T: IntoIterator<Item = &'a CanonicalWordId>>(&mut self, iter: T) {
        self.extend(iter.into_iter().copied());
    }
}

impl IntoIterator for DerivedFrom {
    type Item = CanonicalWordId;
    type IntoIter = std::iter::Chain<
        std::option::IntoIter<CanonicalWordId>,
        btree_set::IntoIter<CanonicalWordId>,
    >;

    fn into_iter(self) -> Self::IntoIter {
        let (one, many) = match self.0 {
            Storage::None => (None, btree_set::IntoIter::default()),
            Storage::One(id) => (Some(id), btree_set::IntoIter::default()),
            Storage::Many(set) => (None, set.into_iter()),
        };
        one.into_iter().chain(many)
    }
}

impl Serialize for DerivedFrom {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let mut state = serializer.serialize_struct("DerivedFrom", 1)?;
        match &self.0 {
            Storage::None => state.serialize_field("inner", &[] as &[CanonicalWordId])?,
            Storage::One(id) => state.serialize_field("inner", std::slice::from_ref(id))?,
            Storage::Many(set) => state.serialize_field("inner", set)?,
        }
        state.end()
    }
}

impl<'de> Deserialize<'de> for DerivedFrom {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename = "DerivedFrom")]
        struct Repr {
            inner: Vec<CanonicalWordId>,
        }

        let mut result = Self::default();
        result.extend(Repr::deserialize(deserializer)?.inner);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_by_sorted_ids() {
        let low = CanonicalWordId::from(1_u64);
        let high = CanonicalWordId::from(9_u64);
        let mut pair = DerivedFrom::default();
        pair.extend([high, low]);
        assert!(DerivedFrom::from_canonical_word_id(low) < pair);
        assert!(pair < DerivedFrom::from_canonical_word_id(high));
    }

    #[test]
    fn duplicate_ids_stay_inline() {
        let id = CanonicalWordId::from(9_u64);
        let mut ids = DerivedFrom::from_canonical_word_id(id);
        ids.insert(id);
        assert!(matches!(ids.0, Storage::One(_)));
        let json = serde_json::json!({"inner": [id, id]});
        let decoded: DerivedFrom = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, ids);
    }
}
