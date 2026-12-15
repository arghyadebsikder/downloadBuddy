use crate::types::Segment;

/// Splits `size` bytes into at most `conns` equal segments, none smaller than `min_seg`.
pub fn plan(size: u64, conns: u8, min_seg: u64) -> Vec<Segment> {
    if size == 0 {
        return vec![];
    }
    let n = (conns.max(1) as u64).min((size / min_seg.max(1)).max(1));
    let (base, extra) = (size / n, size % n);
    let mut start = 0;
    (0..n)
        .map(|i| {
            let len = base + (i < extra) as u64;
            let s = Segment {
                start,
                end: start + len - 1,
                done: 0,
                active: true,
            };
            start += len;
            s
        })
        .collect()
}

/// Splits the largest unfinished segment in half. The busy worker keeps the first half;
/// returns the index of the new segment (second half). A 64 KiB gap keeps the busy
/// worker clear of the split point.
pub fn steal(segs: &mut Vec<Segment>, min_split: u64) -> Option<usize> {
    const GAP: u64 = 64 * 1024;
    let (i, rem) = segs
        .iter()
        .enumerate()
        .filter(|(_, s)| s.active)
        .map(|(i, s)| (i, s.remaining()))
        .max_by_key(|(_, r)| *r)?;
    if rem < 2 * min_split.max(GAP) {
        return None;
    }
    let s = &mut segs[i];
    let mid = s.start + s.done + rem / 2;
    let new = Segment {
        start: mid,
        end: s.end,
        done: 0,
        active: true,
    };
    s.end = mid - 1;
    segs.push(new);
    Some(segs.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn covers(segs: &[Segment], size: u64) {
        let mut v: Vec<_> = segs.iter().map(|s| (s.start, s.end)).collect();
        v.sort();
        let mut next = 0;
        for (a, b) in v {
            assert_eq!(a, next, "gap or overlap");
            next = b + 1;
        }
        assert_eq!(next, size);
    }

    #[test]
    fn plan_sizes() {
        assert!(plan(0, 8, MIB).is_empty());
        for size in [1, MIB - 1, MIB, 10 * MIB + 3, 10 * 1024 * MIB] {
            for c in [1u8, 8, 16] {
                let p = plan(size, c, MIB);
                assert!(p.len() <= c as usize && !p.is_empty());
                covers(&p, size);
                if p.len() > 1 {
                    assert!(p.iter().all(|s| s.end - s.start + 1 >= MIB));
                }
            }
        }
        assert_eq!(plan(100 * MIB, 8, MIB).len(), 8);
        assert_eq!(plan(3 * MIB, 8, MIB).len(), 3);
    }

    #[test]
    fn stealing_covers_every_byte_once() {
        let size = 50 * MIB + 7;
        let mut segs = plan(size, 2, MIB);
        // simulate progress then steal until nothing is left to split
        for s in segs.iter_mut() {
            s.done = 100;
        }
        let mut n = 0;
        while steal(&mut segs, MIB).is_some() {
            n += 1;
            assert!(n < 1000);
        }
        assert!(n > 2);
        // done bytes + remaining bytes still cover the file exactly once
        covers(&segs, size);
        assert!(segs.iter().all(|s| s.start + s.done <= s.end + 1));
    }

    #[test]
    fn nothing_to_steal_when_small() {
        let mut segs = plan(3 * MIB, 3, MIB);
        assert_eq!(steal(&mut segs, MIB), None);
    }
}
