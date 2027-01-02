// SPDX-License-Identifier: GPL-3.0-or-later
//! How many searches run at once.

/// Searches that may read their page and count their facets at once: one and a half per
/// core, rounded up. More of them at once only hold more memory while they take turns on
/// the same cores. With exactly one per core a fifth of the processor stayed idle, since
/// part of each request (rendering, the reply) runs outside its turn, and fewer pages
/// were answered per second. The blocking pool's default (two threads per core) is
/// larger than this, so pages that do not search are not left waiting behind the
/// searches (docs/performance/2026-12-otimizacao.md, step 1).
pub(crate) fn search_slots(cores: usize) -> usize {
    let cores = cores.max(1);
    cores.saturating_add(cores.div_ceil(2))
}

#[cfg(test)]
mod tests {
    use super::search_slots;

    #[test]
    fn three_searches_for_every_two_cores_rounded_up() {
        assert_eq!(search_slots(0), 2);
        assert_eq!(search_slots(1), 2);
        assert_eq!(search_slots(2), 3);
        assert_eq!(search_slots(4), 6);
        assert_eq!(search_slots(16), 24);
        assert_eq!(search_slots(usize::MAX), usize::MAX);
    }
}
