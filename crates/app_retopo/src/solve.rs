//! Large sets of equations with few numbers in each row. The matrix is symmetric; one half is given.

use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMat, Triplet};
use faer::{Mat, Side};

pub struct Solver {
    size: usize,
    entries: Vec<Triplet<usize, usize, f64>>,
    order: Option<SymbolicLlt<usize>>,
    ready: Option<Llt<usize, f64>>,
    matrix: Option<SparseColMat<usize, f64>>,
}

impl Solver {
    pub fn new(size: usize) -> Self {
        Self { size, entries: Vec::with_capacity(size * 5), order: None, ready: None, matrix: None }
    }

    /// Adds to one place, and to its mirror.
    pub fn add(&mut self, a: usize, b: usize, value: f64) {
        self.entries.push(Triplet::new(a.max(b), a.min(b), value));
    }

    /// One row of a sum of squares: `(sum of c * x - goal)^2 * weight`.
    pub fn square(&mut self, right: &mut [f64], terms: &[(usize, f64)], goal: f64, weight: f64) {
        for (i, &(a, x)) in terms.iter().enumerate() {
            right[a] += weight * x * goal;
            self.add(a, a, weight * x * x);
            for &(b, y) in &terms[..i] {
                // The same number twice in a row counts on the diagonal from both sides.
                self.add(a, b, if a == b { 2.0 } else { 1.0 } * weight * x * y);
            }
        }
    }

    /// Pulls one number harder towards what `right` says, after `prepare`.
    pub fn hold(&mut self, i: usize, weight: f64) {
        if let Some(m) = &mut self.matrix
            && let Some(x) = m.get_mut(i, i)
        {
            *x += weight;
        }
    }

    pub fn prepare(&mut self) -> bool {
        if self.matrix.is_none() {
            self.matrix = SparseColMat::try_new_from_triplets(self.size, self.size, &self.entries).ok();
            self.entries = Vec::new();
        }
        let Some(matrix) = &self.matrix else { return false };
        if self.order.is_none() {
            self.order = SymbolicLlt::try_new(matrix.symbolic(), Side::Lower).ok();
        }
        let Some(order) = self.order.clone() else { return false };
        self.ready = Llt::try_new_with_symbolic(order, matrix.as_ref(), Side::Lower).ok();
        self.ready.is_some()
    }

    pub fn solve(&self, right: &[f64]) -> Vec<f64> {
        let Some(ready) = &self.ready else { return vec![0.0; self.size] };
        let b = Mat::from_fn(self.size, 1, |i, _| right[i]);
        let x = ready.solve(&b);
        (0..self.size).map(|i| x[(i, 0)]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_what_it_is_given() {
        let mut s = Solver::new(3);
        let mut right = vec![0.0; 3];
        s.square(&mut right, &[(0, 1.0), (1, -1.0)], 2.0, 3.0);
        s.square(&mut right, &[(2, 1.0), (1, 1.0)], 5.0, 1.0);
        s.square(&mut right, &[(0, 1.0)], 4.0, 1.0);
        assert!(s.prepare());
        let x = s.solve(&right);
        for (a, b) in x.iter().zip([4.0, 2.0, 3.0]) {
            assert!((a - b).abs() < 1e-9, "{x:?}");
        }
    }
}
