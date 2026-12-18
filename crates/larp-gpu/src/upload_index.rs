//! Find a command list's upload blocks without rescanning the entire list
//! for every bound root resource. Only indexes immutable title addresses;
//! the host resources still live in the list and obey the same lifetimes.

/// Most short lists do not justify an index. On a long disjoint list,
/// queries are binary searches, and insertion leaves existing IDs stable.
const INDEX_AT: usize = 12;

pub(crate) struct UploadBlock<T> {
    pub(crate) start: u64,
    pub(crate) len: u64,
    pub(crate) copy: T,
}

impl<T> UploadBlock<T> {
    #[inline]
    fn holds(&self, address: u64) -> bool {
        self.start <= address && address - self.start < self.len
    }
}

/// The order of allocation (including which first match is used if two
/// ranges overlap) is separate from the optional address index.
pub(crate) struct UploadBlocks<T> {
    blocks: Vec<UploadBlock<T>>,
    by_address: Vec<usize>,
    overlapping: bool,
}

impl<T> Default for UploadBlocks<T> {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            by_address: Vec::new(),
            overlapping: false,
        }
    }
}

impl<T> UploadBlocks<T> {
    pub(crate) fn push(&mut self, start: u64, len: u64, copy: T) {
        if len == 0 {
            return;
        }
        self.blocks.push(UploadBlock { start, len, copy });
        let n = self.blocks.len();
        if n < INDEX_AT || self.overlapping {
            return;
        }
        if n == INDEX_AT {
            self.by_address.extend(0..n);
            self.by_address.sort_unstable_by_key(|&i| self.blocks[i].start);
            let overlap = self.by_address.windows(2).any(|p| self.intersects(p[0], p[1]));
            if overlap {
                self.mark_overlapping();
            }
            return;
        }
        debug_assert_eq!(self.by_address.len(), n - 1);
        let at = self.by_address.partition_point(|&i| self.blocks[i].start <= start);
        // Only the neighbors can overlap: before insertion the intervals
        // are disjoint. Do not form start + len, which can overflow.
        if (at != 0 && self.intersects(self.by_address[at - 1], n - 1))
            || (at < self.by_address.len() && self.intersects(n - 1, self.by_address[at]))
        {
            self.mark_overlapping();
            return;
        }
        self.by_address.insert(at, n - 1);
    }

    #[inline]
    fn intersects(&self, left: usize, right: usize) -> bool {
        self.blocks[left].holds(self.blocks[right].start)
    }

    fn mark_overlapping(&mut self) {
        self.overlapping = true;
        self.by_address.clear();
    }

    pub(crate) fn reset(&mut self, keep_bytes: usize) {
        fn clear<T>(v: &mut Vec<T>, keep_bytes: usize) {
            if v.capacity().saturating_mul(std::mem::size_of::<T>()) > keep_bytes {
                *v = Vec::new();
            } else {
                v.clear();
            }
        }
        clear(&mut self.blocks, keep_bytes);
        clear(&mut self.by_address, keep_bytes);
        self.overlapping = false;
    }

    pub(crate) fn copies_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.blocks.iter_mut().map(|b| &mut b.copy)
    }

    #[inline]
    fn find(&self, address: u64) -> Option<usize> {
        if self.by_address.is_empty() {
            return self.blocks.iter().position(|b| b.holds(address));
        }
        let at = self.by_address.partition_point(|&i| self.blocks[i].start <= address);
        let i = self.by_address[at.checked_sub(1)?];
        self.blocks[i].holds(address).then_some(i)
    }

    #[inline]
    pub(crate) fn get(&self, address: u64) -> Option<&UploadBlock<T>> {
        self.find(address).map(|i| &self.blocks[i])
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, address: u64) -> Option<&mut UploadBlock<T>> {
        self.find(address).map(|i| &mut self.blocks[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_as_linear(b: &UploadBlocks<usize>, a: u64) {
        let expected = b.blocks.iter().find(|x| x.holds(a)).map(|x| x.copy);
        assert_eq!(b.get(a).map(|x| x.copy), expected, "address {a}");
    }

    #[test]
    fn lists_are_indexed_only_after_the_threshold_and_allow_arbitrary_order() {
        let mut b = UploadBlocks::default();
        for i in (0..400usize).rev() {
            b.push((i * 13) as u64, 8, i + 1);
            assert_eq!(b.by_address.is_empty(), b.blocks.len() < INDEX_AT);
        }
        let block = b.get_mut(25 * 13 + 1).unwrap();
        block.copy = 900;
        assert_eq!(b.copies_mut().filter(|x| **x == 900).count(), 1);
        assert_eq!(b.get(25 * 13 + 7).map(|x| x.copy), Some(900));
        assert!(b.get(25 * 13 + 8).is_none());
        for address in 0..5201 {
            same_as_linear(&b, address);
        }
    }

    #[test]
    fn first_match_is_preserved_if_a_later_range_overlaps() {
        let mut b = UploadBlocks::default();
        for i in 0..40usize {
            b.push((i * 8) as u64, 8, i);
        }
        assert_eq!(b.by_address.len(), 40);
        b.push(10, 24, 500);
        assert!(b.overlapping && b.by_address.is_empty());
        assert_eq!(b.get(12).map(|x| x.copy), Some(1));
        b.push(8, 8, 501);
        assert_eq!(b.get(12).map(|x| x.copy), Some(1));
    }

    #[test]
    fn correctness_at_threshold_and_at_maximum_address() {
        let mut b = UploadBlocks::default();
        b.push(2, 4, 10);
        b.push(2, 8, 20);
        for i in 0..100usize {
            b.push((20 + 10 * i) as u64, 1, i);
        }
        assert!(b.overlapping && b.get(5).unwrap().copy == 10);
        b.reset(256 << 10);
        for i in 0..40 {
            b.push(i * 8, 5, i as usize);
        }
        b.push(u64::MAX - 3, 9, 700);
        assert_eq!(b.by_address.len(), 41);
        assert_eq!(b.get(u64::MAX).unwrap().copy, 700);
        assert!(b.get(u64::MAX - 4).is_none());
        b.push(u64::MAX, 1, 800);
        assert!(b.overlapping);
        assert_eq!(b.get(u64::MAX).unwrap().copy, 700);
        b.push(999, 0, 900);
        assert!(b.get(999).is_none());
    }

    #[test]
    fn unaligned_and_overlapping_sequences_match_linear_lookup() {
        let mut seed = 37u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            seed >> 16
        };
        for trial in 0..150 {
            let mut b = UploadBlocks::default();
            for i in 0..120usize {
                let (a, len) = if trial % 2 == 0 {
                    ((next() % 400) * 64 + 3, 64)
                } else {
                    (next() % 25_000, next() % 127)
                };
                b.push(a, len, i);
                for address in [a, a + len, a + 1, next() % 25_000] {
                    same_as_linear(&b, address);
                }
            }
        }
    }
}
