use rand::RngExt;
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;
use std::collections::{BinaryHeap, HashSet};

struct Node {
    vector: Vec<Vec<f32>>,
    nei: HashMap<usize, Vec<usize>>,
}

impl Node {
    fn new(vec: Vec<Vec<f32>>, level: usize) -> Self {
        let mut nei = HashMap::with_capacity(level + 1);
        for l in 0..=level {
            nei.insert(l, Vec::new());
        }
        Node { vector: vec, nei }
    }
}

#[derive(Copy, Clone, Debug)]
struct Candidate {
    dist: f32,
    id: usize,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.dist.total_cmp(&other.dist) == Ordering::Equal && self.id == other.id
    }
}

impl Eq for Candidate {}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.dist
            .total_cmp(&other.dist)
            .then_with(|| self.id.cmp(&other.id))
    }
}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub struct HNSWGraph {
    nodes: Vec<Node>,
    entry_point: Option<usize>,
    max_level: usize,
    m: usize,
    m_max0: usize,
    ef_construction: usize,
    m_inv_ln: f64,
    rng: rand::rngs::ThreadRng,
}

impl HNSWGraph {
    pub fn new(m: usize, ef_construction: usize) -> Self {
        assert!(m >= 2, "m must be at least 2");
        HNSWGraph {
            nodes: Vec::new(),
            entry_point: None,
            max_level: 0,
            m,
            m_max0: 2 * m,
            ef_construction,
            m_inv_ln: 1.0 / (m as f64).ln(),
            rng: rand::rng(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn insert_node(&mut self, vec: Vec<Vec<f32>>) {
        let u: f64 = 1.0 - self.rng.random_range(0.0..1.0);
        let level = (-u.ln() * self.m_inv_ln) as usize;

        self.nodes.push(Node::new(vec, level));
        let new_node_idx = self.nodes.len() - 1;

        if new_node_idx == 0 {
            self.entry_point = Some(0);
            self.max_level = level;
            return;
        }

        let mut ep = self.entry_point;
        for l in (level + 1..=self.max_level).rev() {
            let w = self.search_level(&self.nodes[new_node_idx].vector, ep.unwrap(), l, 1);
            ep = Some(w.iter().min().unwrap().id);
        }

        for l in (0..=self.max_level.min(level)).rev() {
            let w = self.search_level(
                &self.nodes[new_node_idx].vector,
                ep.unwrap(),
                l,
                self.ef_construction,
            );
            let l_cand: Vec<usize> = w.iter().map(|&e| e.id).collect();
            let nei = self.select_neighbours(self.m, new_node_idx, &l_cand);
            for n in nei.iter() {
                let nei_arr = self.nodes[new_node_idx].nei.entry(l).or_default();
                nei_arr.push(*n);

                let nei_nei_arr = self.nodes[*n].nei.entry(l).or_default();
                nei_nei_arr.push(new_node_idx);
            }

            let ml = if l == 0 { self.m_max0 } else { self.m };
            for &n in &nei {
                if self.nodes[n].nei[&l].len() > ml {
                    let pruned = self.select_neighbours(ml, n, &self.nodes[n].nei[&l]);
                    self.nodes[n].nei.insert(l, pruned);
                }
            }

            ep = Some(w.iter().min().unwrap().id);
        }

        if level > self.max_level {
            self.max_level = level;
            self.entry_point = Some(new_node_idx);
        }
    }

    fn select_neighbours(
        &self,
        m: usize,
        node: usize,
        candidate_node_idx_slice: &[usize],
    ) -> Vec<usize> {
        let mut candidates: Vec<(f32, usize)> = candidate_node_idx_slice
            .iter()
            .copied()
            .filter(|&idx| idx != node)
            .map(|idx| {
                (
                    Self::dist(&self.nodes[node].vector, &self.nodes[idx].vector),
                    idx,
                )
            })
            .collect();
        candidates.sort_unstable_by(|(dist_a, _), (dist_b, _)| dist_a.total_cmp(dist_b));

        let mut selected: Vec<usize> = Vec::with_capacity(m);
        let mut discarded: Vec<usize> = Vec::new();

        for (dist_to_node, cand) in candidates {
            if selected.len() == m {
                break;
            }
            let is_closer_to_node = selected.iter().all(|&r| {
                dist_to_node < Self::dist(&self.nodes[cand].vector, &self.nodes[r].vector)
            });

            if is_closer_to_node {
                selected.push(cand);
            } else {
                discarded.push(cand);
            }
        }

        for dis in discarded {
            if selected.len() == m {
                break;
            }
            selected.push(dis);
        }

        selected
    }

    pub fn search(&self, q: &[Vec<f32>], k: usize, ef_search: usize) -> Option<Vec<usize>> {
        if self.is_empty() {
            return None;
        }

        let mut ep = self.entry_point?;
        let ll = self.max_level;

        for l in (1..=ll).rev() {
            let w = self.search_level(q, ep, l, 1);
            ep = w.iter().min().unwrap().id;
        }

        let w = self.search_level(q, ep, 0, ef_search.max(k));

        let res: Vec<usize> = w
            .into_sorted_vec()
            .into_iter()
            .take(k)
            .map(|ele| ele.id)
            .collect();
        Some(res)
    }

    fn dist(_v1: &[Vec<f32>], _v2: &[Vec<f32>]) -> f32 {
        0.0
    }

    fn search_level(
        &self,
        q: &[Vec<f32>],
        ep: usize,
        level: usize,
        ef_search: usize,
    ) -> BinaryHeap<Candidate> {
        let ep_cand = Candidate {
            dist: Self::dist(&self.nodes[ep].vector, q),
            id: ep,
        };
        let mut res: BinaryHeap<Candidate> = BinaryHeap::new();
        let mut cand: BinaryHeap<Reverse<Candidate>> = BinaryHeap::new();
        res.push(ep_cand);
        cand.push(Reverse(ep_cand));

        let mut visited: HashSet<usize> = HashSet::new();
        visited.insert(ep);

        while let Some(Reverse(candi)) = cand.pop() {
            if res.len() >= ef_search
                && res
                    .peek()
                    .is_some_and(|furthest| candi.dist > furthest.dist)
            {
                break;
            }

            let Some(neighbors) = self.nodes[candi.id].nei.get(&level) else {
                continue;
            };

            for &nei in neighbors {
                if !visited.insert(nei) {
                    continue;
                }

                let dist_nei = Self::dist(&self.nodes[nei].vector, q);
                if res.len() < ef_search
                    || res.peek().is_some_and(|furthest| dist_nei < furthest.dist)
                {
                    let next = Candidate {
                        dist: dist_nei,
                        id: nei,
                    };
                    cand.push(Reverse(next));
                    res.push(next);
                    if res.len() > ef_search {
                        res.pop();
                    }
                }
            }
        }

        res
    }
}
