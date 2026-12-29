//! What is kept from one scene to the next, found by its content.

use bevy_platform::collections::HashMap;
use std::hash::Hash;

/// Values made from contents, for as long as the scene has the contents.
///
/// Different contents can share a key, so each hit is compared.
pub(crate) struct Contents<K, C, V>(HashMap<K, Vec<Known<C, V>>>);

struct Known<C, V> {
    content: C,
    value: V,
    /// Whether the scene being built has it.
    used: bool,
}

impl<K, C, V> Default for Contents<K, C, V> {
    fn default() -> Self {
        Self(HashMap::default())
    }
}

impl<K: Eq + Hash, C, V: Clone> Contents<K, C, V> {
    /// The value of the content that is the `same`, or of a new one.
    pub(crate) fn find<E>(
        &mut self,
        key: K,
        same: impl Fn(&C) -> bool,
        make: impl FnOnce() -> Result<(C, V), E>,
    ) -> Result<V, E> {
        let bucket = self.0.entry(key).or_default();
        if let Some(known) = bucket.iter_mut().find(|known| same(&known.content)) {
            known.used = true;
            return Ok(known.value.clone());
        }
        let (content, value) = make()?;
        bucket.push(Known {
            content,
            value: value.clone(),
            used: true,
        });
        Ok(value)
    }

    /// Drops what has not been found since the last time.
    pub(crate) fn sweep(&mut self) {
        self.0.retain(|_, bucket| {
            bucket.retain_mut(|known| std::mem::take(&mut known.used));
            !bucket.is_empty()
        });
    }
}
