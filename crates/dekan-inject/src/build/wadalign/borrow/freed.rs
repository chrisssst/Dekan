use std::collections::{HashMap, HashSet, VecDeque};

pub fn reachable(forward: &HashMap<u64, Vec<u64>>, roots: &[u64]) -> HashSet<u64> {
    let mut seen: HashSet<u64> = roots.iter().copied().collect();
    let mut queue: VecDeque<u64> = roots.iter().copied().collect();
    while let Some(node) = queue.pop_front() {
        let Some(children) = forward.get(&node) else {
            continue;
        };
        for &child in children {
            if seen.insert(child) {
                queue.push_back(child);
            }
        }
    }
    seen
}

pub fn freed_slots(
    before: &HashMap<u64, Vec<u64>>,
    after: &HashMap<u64, Vec<u64>>,
    roots: &[u64],
) -> HashSet<u64> {
    let before_set = reachable(before, roots);
    let after_set = reachable(after, roots);
    before_set.difference(&after_set).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(u64, &[u64])]) -> HashMap<u64, Vec<u64>> {
        edges
            .iter()
            .map(|(node, children)| (*node, children.to_vec()))
            .collect()
    }

    #[test]
    fn reachable_walks_the_whole_tree() {
        let forward = graph(&[(1, &[2, 3]), (2, &[4]), (3, &[5])]);
        let set = reachable(&forward, &[1]);
        assert_eq!(set, [1, 2, 3, 4, 5].into_iter().collect());
    }

    #[test]
    fn freed_is_before_minus_after() {
        let before = graph(&[(1, &[2, 3]), (2, &[4]), (3, &[5])]);
        let after = graph(&[(1, &[2]), (2, &[4])]);
        let freed = freed_slots(&before, &after, &[1]);
        assert_eq!(freed, [3, 5].into_iter().collect());
    }

    #[test]
    fn freed_empty_when_nothing_changes() {
        let forward = graph(&[(1, &[2]), (2, &[3])]);
        let freed = freed_slots(&forward, &forward, &[1]);
        assert!(freed.is_empty());
    }

    #[test]
    fn reachable_tolerates_cycles() {
        let forward = graph(&[(1, &[2]), (2, &[1, 3])]);
        let set = reachable(&forward, &[1]);
        assert_eq!(set, [1, 2, 3].into_iter().collect());
    }
}
