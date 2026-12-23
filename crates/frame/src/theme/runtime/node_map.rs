//! Maps keyed by node: a page's layout and plan look nodes up many times
//! for each binding, at every new size a page is drawn at. A node's id is a
//! random v4 UUID, already well spread, so folding its bytes is as good a
//! hash as SipHash's, at a fraction of the cost (SipHash was most of what
//! laying out a track panel row at a new height cost).

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

/// A hasher for ids that are random already: folds what it's given.
#[derive(Default, Clone, Copy)]
pub(crate) struct Folding(u64);

impl Hasher for Folding {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(word))
                .wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

/// A map keyed by node.
pub(crate) type NodeMap<V> =
    HashMap<crate::document::proto::NodeId, V, BuildHasherDefault<Folding>>;

/// A set of nodes.
pub(crate) type NodeSet = HashSet<crate::document::proto::NodeId, BuildHasherDefault<Folding>>;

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
            .map(|id| {
                std::hash::BuildHasher::hash_one(&BuildHasherDefault::<Folding>::default(), id)
            })
            .collect();
        assert_eq!(hashes.len(), ids.len(), "no two ids hash alike");
    }
}
