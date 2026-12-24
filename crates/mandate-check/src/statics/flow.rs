//! The unfolded control-flow graph of one workflow, for G2's gate rule
//! (spec/assurance.md "The gate rule"): the walk of `super::gates` adds a
//! node for each place the rule reads, in the order the run reaches it, and
//! an edge for each way the run goes on from it ("Hesap"). The rule is then
//! reachability: no fixed point, no order of iteration.
//!
//! A node may be an event (a place that asks a person, a `verify`, a
//! critical effect, a checked `plan` or `delegate`), a `return`, a checked
//! effect (one the rule refuses a way to) or a node that spends the budget.
//! An edge is a gate when it leaves a place only a person's answer lets the
//! run pass this way.
//!
//! Reading the graph takes steps of the gate check's bound
//! (`mandate_ir::limits::GATE_STEPS`, [`Steps`]), so that its work is at
//! most a fixed amount for each step: finding the post-dominators takes one
//! for each node and each edge as the edges are turned round, for each
//! visit of a node in the walk back from the exit, for each node and each
//! edge in each round, and for each climb toward a common post-dominator;
//! each branch takes one for each of its points, and, each time its ways are
//! followed, one for each node reached and each edge looked at, and, for
//! each effect it reaches with no gate, one for each 64 bytes of its place. When the
//! steps run out the graph is not read, and the workflow is E0105.

use std::collections::{HashSet, VecDeque};

use mandate_ir::compare_utf16;

/// One node of the graph.
#[derive(Default)]
pub(super) struct Node {
    /// Its place in the program the checks read.
    pub(super) path: String,
    /// The nodes the run can go on to, each with whether the edge is a gate.
    pub(super) succ: Vec<(usize, bool)>,
    /// A place that asks a person, a `verify`, a critical effect (exempt
    /// too), or a checked `plan` or `delegate`.
    pub(super) event: bool,
    /// A place that asks a person (a kind of place of `crate::asks`).
    pub(super) ask: bool,
    /// A `return`.
    pub(super) ret: bool,
    /// The run spends budget here (a model is called).
    pub(super) budget: bool,
    /// A checked effect, by the effect it names.
    pub(super) checked: Option<String>,
}

/// A model branch: its place (the decision's path), its branch points, and
/// whether it is an `until`.
pub(super) struct Branch {
    pub(super) path: String,
    pub(super) points: Vec<usize>,
    pub(super) until: bool,
}

/// What is left of the steps of the gate check as the graph is read.
pub(super) struct Steps {
    /// The steps left.
    pub(super) left: usize,
}

impl Steps {
    /// One step: `None` once no step is left.
    fn take(&mut self) -> Option<()> {
        self.take_n(1)
    }

    /// `n` steps: `None` once they are more than are left.
    fn take_n(&mut self, n: usize) -> Option<()> {
        self.left = self.left.checked_sub(n)?;
        Some(())
    }
}

/// The graph of one workflow.
#[derive(Default)]
pub(super) struct Graph {
    pub(super) nodes: Vec<Node>,
    pub(super) branches: Vec<Branch>,
    /// Each edge, so that one already there is found in a fixed time.
    edges: HashSet<(usize, usize, bool)>,
}

/// A checked effect a decision reaches with no gate on the way: the
/// effect's node, the decision's path, and the reason.
pub(super) struct Ungated {
    pub(super) effect: usize,
    pub(super) decision: String,
    pub(super) reason: &'static str,
}

impl Graph {
    /// A new node at `path`, with no edges.
    pub(super) fn add(&mut self, path: String) -> usize {
        self.nodes.push(Node {
            path,
            ..Node::default()
        });
        self.nodes.len().saturating_sub(1)
    }

    /// An edge from `from` to `to`, a gate when `gate` is.
    pub(super) fn edge(&mut self, from: usize, to: usize, gate: bool) {
        if let Some(n) = self.nodes.get_mut(from)
            && self.edges.insert((from, to, gate))
        {
            n.succ.push((to, gate));
        }
    }

    /// The node `n`, to mark.
    pub(super) fn at(&mut self, n: usize) -> Option<&mut Node> {
        self.nodes.get_mut(n)
    }

    /// Each node's immediate post-dominator toward `exit` (`exit` its own),
    /// `None` for a node from which no path reaches `exit` (an error no
    /// handler catches ends the run, with no edge), and each node's number
    /// in the post-order of the walk back from `exit`.
    /// `None` when the steps run out.
    fn post_dominators(
        &self,
        exit: usize,
        steps: &mut Steps,
    ) -> Option<(Vec<Option<usize>>, Vec<usize>)> {
        let n = self.nodes.len();
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, node) in self.nodes.iter().enumerate() {
            steps.take()?;
            for &(s, _) in &node.succ {
                steps.take()?;
                if let Some(p) = preds.get_mut(s) {
                    p.push(i);
                }
            }
        }
        // Post-order of the depth-first walk over the reversed edges.
        let mut number = vec![usize::MAX; n];
        let mut order = Vec::new();
        let mut seen = vec![false; n];
        let mut stack: Vec<(usize, usize)> = vec![(exit, 0)];
        if let Some(s) = seen.get_mut(exit) {
            *s = true;
        }
        while let Some((v, i)) = stack.pop() {
            steps.take()?;
            let next = preds.get(v).and_then(|p| p.get(i)).copied();
            match next {
                Some(u) => {
                    stack.push((v, i.saturating_add(1)));
                    if seen.get(u) == Some(&false) {
                        if let Some(s) = seen.get_mut(u) {
                            *s = true;
                        }
                        stack.push((u, 0));
                    }
                }
                None => {
                    if let Some(x) = number.get_mut(v) {
                        *x = order.len();
                    }
                    order.push(v);
                }
            }
        }
        let mut idom: Vec<Option<usize>> = vec![None; n];
        if let Some(x) = idom.get_mut(exit) {
            *x = Some(exit);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for &v in order.iter().rev() {
                steps.take()?;
                if v == exit {
                    continue;
                }
                let mut new: Option<usize> = None;
                for &(s, _) in self
                    .nodes
                    .get(v)
                    .map(|x| x.succ.as_slice())
                    .unwrap_or_default()
                {
                    steps.take()?;
                    if idom.get(s).copied().flatten().is_none() {
                        continue;
                    }
                    new = Some(match new {
                        None => s,
                        Some(m) => intersect(&idom, &number, m, s, steps)?,
                    });
                }
                if new.is_some() && idom.get(v).copied().flatten() != new {
                    if let Some(x) = idom.get_mut(v) {
                        *x = new;
                    }
                    changed = true;
                }
            }
        }
        Some((idom, number))
    }

    /// Each checked effect that a decision reaches with no gate on the way
    /// (G2 "Kapı kuralı"), once for each branch instance that does; `None`
    /// when the steps run out.
    pub(super) fn ungated(&self, exit: usize, steps: &mut Steps) -> Option<Vec<Ungated>> {
        let (idom, number) = self.post_dominators(exit, steps)?;
        let mut out = Vec::new();
        // Which search reached each node last: one array for every search,
        // so that a search costs what it reaches, not the graph's size.
        let mut seen = vec![0usize; self.nodes.len()];
        let mut search = 0usize;
        for b in &self.branches {
            // J: the first node every path from a branch point to the exit
            // goes through.
            let mut j = None;
            for &p in &b.points {
                steps.take()?;
                let Some(d) = idom.get(p).copied().flatten().filter(|_| p != exit) else {
                    continue;
                };
                j = Some(match j {
                    None => d,
                    Some(a) => intersect(&idom, &number, a, d, steps)?,
                });
            }
            search = search.saturating_add(1);
            let region = self.reach(&b.points, j, false, (&mut seen, search), steps)?;
            let decision = region
                .iter()
                .any(|&i| self.nodes.get(i).is_some_and(|n| n.event));
            if !decision {
                continue;
            }
            let early = region
                .iter()
                .any(|&i| self.nodes.get(i).is_some_and(|n| n.ret));
            let reason = if early {
                "early_return"
            } else if b.until {
                "loop"
            } else {
                "branch"
            };
            search = search.saturating_add(1);
            let mut effects: Vec<usize> = self
                .reach(&b.points, None, true, (&mut seen, search), steps)?
                .into_iter()
                .filter(|&i| self.nodes.get(i).is_some_and(|n| n.checked.is_some()))
                .collect();
            effects.sort_unstable();
            for i in effects {
                // The decision's place is copied: a step for each 64 bytes.
                steps.take_n(b.path.len() / 64)?;
                out.push(Ungated {
                    effect: i,
                    decision: b.path.clone(),
                    reason,
                });
            }
        }
        Some(out)
    }

    /// The nodes reached from `from` (by an edge, so a start is reached only
    /// when an edge leads back to it), never entering `stop`; over edges that
    /// are not gates only, when `ungated`; `None` when the steps run out.
    /// `seen` marks a node this search (`search`, new for each) reached.
    fn reach(
        &self,
        from: &[usize],
        stop: Option<usize>,
        ungated: bool,
        (seen, search): (&mut [usize], usize),
        steps: &mut Steps,
    ) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        let mut queue: VecDeque<usize> = VecDeque::new();
        for &v in from {
            steps.take()?;
            queue.push_back(v);
        }
        while let Some(v) = queue.pop_front() {
            steps.take()?;
            for &(s, gate) in self
                .nodes
                .get(v)
                .map(|x| x.succ.as_slice())
                .unwrap_or_default()
            {
                steps.take()?;
                if (ungated && gate) || Some(s) == stop {
                    continue;
                }
                if let Some(x) = seen.get_mut(s)
                    && *x != search
                {
                    *x = search;
                    out.push(s);
                    queue.push_back(s);
                }
            }
        }
        Some(out)
    }
}

/// The nearest common post-dominator of `a` and `b`; `None` when the
/// steps run out.
fn intersect(
    idom: &[Option<usize>],
    number: &[usize],
    mut a: usize,
    mut b: usize,
    steps: &mut Steps,
) -> Option<usize> {
    let num = |x: usize| number.get(x).copied().unwrap_or(usize::MAX);
    let up = |x: usize| idom.get(x).copied().flatten().unwrap_or(x);
    while a != b {
        steps.take()?;
        while num(a) < num(b) {
            steps.take()?;
            let n = up(a);
            if n == a {
                return Some(b);
            }
            a = n;
        }
        while num(b) < num(a) {
            steps.take()?;
            let n = up(b);
            if n == b {
                return Some(a);
            }
            b = n;
        }
    }
    Some(a)
}

/// Whether the decision at `a` comes before `b` in the order a gate
/// diagnostic names the smaller one (UTF-16).
pub(super) fn smaller(a: &str, b: &str) -> bool {
    compare_utf16(a, b).is_lt()
}
