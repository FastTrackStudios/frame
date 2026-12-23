//! Maps keyed by node: a page's layout and plan look nodes up many times
//! for each binding, at every new size a page is drawn at. A node's id is
//! sixteen bytes, so two multiplications spread it as well as SipHash does at
//! a fraction of the cost (SipHash was most of what laying out a track panel
//! row at a new height cost). Ids come from documents, and a document may be
//! made to have ids that collide: the multiplications are keyed, anew in
//! every process.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::OnceLock;

/// This process's keys.
fn keys() -> [u64; 2] {
    static KEYS: OnceLock<[u64; 2]> = OnceLock::new();
    *KEYS.get_or_init(|| {
        let s = RandomState::new();
        [s.hash_one(1u8), s.hash_one(2u8)]
    })
}

/// Makes [`Folding`]s with the process's keys.
#[derive(Clone, Copy)]
pub(crate) struct Keyed([u64; 2]);

impl Default for Keyed {
    fn default() -> Self {
        Self(keys())
    }
}

impl BuildHasher for Keyed {
    type Hasher = Folding;
    fn build_hasher(&self) -> Folding {
        Folding {
            state: self.0[0],
            key: self.0[1],
        }
    }
}

/// Folds what it's given with a keyed 64 × 64 → 128 bit multiplication.
#[derive(Clone, Copy)]
pub(crate) struct Folding {
    state: u64,
    key: u64,
}

impl Folding {
    fn fold(&mut self, a: u64, b: u64) {
        let m = u128::from(a ^ self.state) * u128::from(b ^ self.key);
        self.state = (m as u64 ^ (m >> 64) as u64).wrapping_add(self.key.rotate_left(23));
    }
}

impl Hasher for Folding {
    fn finish(&self) -> u64 {
        self.state
    }

    fn write(&mut self, bytes: &[u8]) {
        let word = |b: &[u8]| {
            let mut w = [0u8; 8];
            w[..b.len()].copy_from_slice(b);
            u64::from_le_bytes(w)
        };
        for chunk in bytes.chunks(16) {
            let (a, b) = chunk.split_at(chunk.len().min(8));
            self.fold(word(a), word(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.fold(n, 0);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

/// A map keyed by node.
pub(crate) type NodeMap<V> = HashMap<crate::document::proto::NodeId, V, Keyed>;

/// A set of nodes.
pub(crate) type NodeSet = HashSet<crate::document::proto::NodeId, Keyed>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::proto::NodeId;

    #[test]
    fn nodes_are_found_and_spread() {
        let ids: Vec<NodeId> = (0..1_000).map(|_| NodeId::new()).collect();
        let map: NodeMap<usize> = ids.iter().enumerate().map(|(n, id)| (*id, n)).collect();
        assert!(
            ids.iter()
                .enumerate()
                .all(|(n, id)| map.get(id) == Some(&n))
        );
        let hashes: HashSet<u64> = ids
            .iter()
            .map(|id| std::hash::BuildHasher::hash_one(&Keyed::default(), id))
            .collect();
        assert_eq!(hashes.len(), ids.len(), "no two ids hash alike");
    }

    #[test]
    fn ids_made_to_collide_do_not() {
        // All alike to a hasher that folds with a constant known to everyone.
        const K: u64 = 0x51_7c_c1_b7_27_22_0a_95;
        let start = 16u64.wrapping_mul(K).rotate_left(5);
        let ids: Vec<NodeId> = (1..=1_000u64)
            .map(|a| {
                let b = (start ^ a).wrapping_mul(K).rotate_left(5);
                let mut bytes = [0u8; 16];
                bytes[..8].copy_from_slice(&a.to_le_bytes());
                bytes[8..].copy_from_slice(&b.to_le_bytes());
                NodeId(uuid::Uuid::from_bytes(bytes))
            })
            .collect();
        let hashes: HashSet<u64> = ids.iter().map(|id| Keyed::default().hash_one(id)).collect();
        assert_eq!(hashes.len(), ids.len());
    }
}
