use rand::RngExt;
use std::cmp::{Ordering, Reverse};
use std::collections::HashMap;
use std::collections::{BinaryHeap, HashSet};

struct Node {
    vector: Vec<Vec<f32>>,
    nei: HashMap<usize, Vec<usize>>,
}

impl Node {
    fn new(vec: Vec<Vec<f32>>) -> Self {
        Node {
            vector: vec,
            nei: HashMap::new(),
        }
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

struct HNSWGraph {
    nodes: Vec<Node>,
    entry_point: Option<usize>,
    max_level: usize,
    m: usize,
    m_max0: usize,
    ef_construction: u32,
    m_inv_ln: f64,
    rng: rand::rngs::ThreadRng,
}

impl HNSWGraph {
    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn insert_node(&mut self, vec: Vec<Vec<f32>>) {
        let u: f64 = 1.0 - self.rng.random_range(0.0..1.0);
        let level = (-u.ln() * self.m_inv_ln) as usize;

        self.nodes.push(Node {
            vector: vec,
            nei: HashMap::new(),
        });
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
        let mut selected: BinaryHeap<usize> = BinaryHeap::new();
        let mut discarded: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
        let mut candidates: Vec<(f32, usize)> = candidate_node_idx_slice
            .iter()
            .map(|&idx| -> (f32, usize) {
                (
                    Self::dist(&self.nodes[node].vector, &self.nodes[idx].vector),
                    idx,
                )
            })
            .collect();
        candidates.sort_unstable_by(|(dist_a, _), (dist_b, _)| dist_a.total_cmp(dist_b));
        let cand_sorted_idx: Vec<usize> = candidates.into_iter().map(|(_, idx)| idx).collect();

        for cand in cand_sorted_idx {
            if let Some(sel) = selected.peek() {
                if Self::dist(&self.nodes[node].vector, &self.nodes[cand].vector)
                    < Self::dist(&self.nodes[node].vector, &self.nodes[*sel].vector)
                {
                    selected.push(cand);
                } else {
                    discarded.push(Reverse(cand));
                }
            }
        }

        while selected.len() < m
            && let Some(Reverse(dis)) = discarded.pop()
        {
            selected.push(dis);
        }

        selected.into_iter().map(|e| e).collect()
    }

    fn search(&self, q: Vec<Vec<f32>>, k: usize, ef_search: usize) -> Option<Vec<usize>> {
        if self.is_empty() {
            return None;
        }

        let mut ep = self.entry_point;
        let ll = self.max_level;

        for l in ll..0 {
            let w = self.search_level(&q, ep.unwrap(), l, 1);
            ep = Some(w.peek().unwrap().id);
        }

        let w = self.search_level(&q, ep.unwrap(), ef_search, 0);

        let res: Vec<usize> = w.iter().take(k).map(|ele| ele.id).collect();
        Some(res)
    }

    fn dist(v1: &[Vec<f32>], v2: &[Vec<f32>]) -> f32 {
        0 as f32
    }

    fn search_level(
        &self,
        q: &Vec<Vec<f32>>,
        ep: usize,
        level: usize,
        ef_search: u32,
    ) -> BinaryHeap<Candidate> {
        let mut res: BinaryHeap<Candidate> = BinaryHeap::new();
        let mut cand: BinaryHeap<Reverse<Candidate>> = BinaryHeap::new();
        cand.push(Reverse(Candidate {
            dist: Self::dist(&self.nodes[ep].vector, q),
            id: ep,
        }));
        let mut visited: HashSet<usize> = HashSet::new();
        visited.insert(ep);

        while let Some(Reverse(candi)) = cand.pop() {
            for &nei in self.nodes[candi.id].nei[&level].iter() {
                if visited.contains(&nei) {
                    continue;
                }

                let dist_nei = Self::dist(&self.nodes[nei].vector, q);
                if res.len() < ef_search as usize
                    || res.peek().is_some_and(|res_cand| dist_nei < res_cand.dist)
                {
                    let next = Candidate {
                        dist: dist_nei,
                        id: nei,
                    };
                    cand.push(Reverse(next));
                    res.push(next);
                    visited.insert(nei);
                    if res.len() > ef_search as usize {
                        res.pop();
                    }
                }
            }
        }

        res
    }
}
