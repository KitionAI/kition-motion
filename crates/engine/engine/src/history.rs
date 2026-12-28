//! Branching undo history (the History panel; better than the usual model, whose undo is a
//! straight line).
//!
//! [`History`] keeps the usual linear model as its working line — `undo` (the states
//! before each step, oldest first) and `redo` (undone states, next first) — and adds
//! **branches**: when you undo and then do something new, the undone states are not thrown
//! away but kept as a [`Branch`] hanging off the state they grew from. [`History::tree`] lists
//! every state as a tree and [`Session::goto_history`] jumps to any of them, on any branch: the
//! path to the target becomes the working line, and the line you left becomes a branch.
//!
//! States are whole-project snapshots (`Arc<Project>`), identified by their address while the
//! history holds them ([`HistoryNode::id`]), so ids stay valid across undo, redo and jumps.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use kition_motion_project::Project;
use serde::Serialize;

use crate::Session;

/// Label of the oldest state in the history (the project as opened, or the oldest state kept).
pub const ROOT_LABEL: &str = "Original";

/// Undo history of whole-project snapshots.
#[derive(Clone, Default)]
pub struct History {
    /// The states before each step on the working line, oldest first: (step label, state).
    pub undo: Vec<(String, Arc<Project>)>,
    /// Undone steps, the next one last: (step label, the state it leads to).
    pub redo: Vec<(String, Arc<Project>)>,
    /// Key of the last merged step: a continuous gesture with the same key folds into one step.
    pub merge_key: Option<String>,
    /// The keyframe drags of this scope, one of each caller at most: an extension shares the
    /// person's history but drags its own keys.
    pub(crate) key_moves: Vec<Arc<crate::KeyMove>>,
    /// Alternative futures kept when a new step was made after undoing.
    pub branches: Vec<Branch>,
    /// How many of the project KDM state's own undo steps each step is worth ([`crate::kdm_bridge`]).
    pub kdm: KdmSteps,
    /// A jump to another state ([`Session::goto_history`]) not replicated yet: the bridge writes
    /// it as one change that is no step of anyone's (the history's branches stay this person's).
    pub jumped: bool,
    /// The states that someone else's change came after ([`History::others_changed`]).
    pub(crate) old: Vec<Weak<Project>>,
    /// The project as the other undo scope took over ([`Session::use_scope`]).
    pub(crate) left: Option<Arc<Project>>,
}

/// The KDM state undo steps each history step is worth ([`crate::kdm_bridge`]), by the state its
/// entry holds: an undo entry's state before the step, a redo entry's state after it. Weak, so a
/// state the history let go frees its entry; a step listed nowhere is worth none (it changed
/// nothing the KDM state keeps, or it was taken while there was no KDM state).
#[derive(Clone, Default)]
pub struct KdmSteps {
    undo: Vec<(Weak<Project>, u32)>,
    redo: Vec<(Weak<Project>, u32)>,
    /// In a project edited live, the undo steps of the KDM state that wait for the server, oldest
    /// first: the numbers of the first and the last change of each ([`History::accepted`]).
    waiting: Vec<(u64, u64)>,
    /// Whether the next change of the KDM state's open undo group joins the last of `waiting`.
    joins: bool,
}

impl KdmSteps {
    /// The count of an entry whose steps the KDM state held and no longer does.
    pub(crate) const LOST: u32 = u32::MAX;

    fn position(list: &[(Weak<Project>, u32)], state: &Arc<Project>) -> Option<usize> {
        list.iter().position(|(w, _)| w.strong_count() > 0 && std::ptr::eq(w.as_ptr(), Arc::as_ptr(state)))
    }

    fn put(list: &mut Vec<(Weak<Project>, u32)>, state: &Arc<Project>, steps: u32) {
        list.retain(|(w, _)| w.strong_count() > 0);
        match Self::position(list, state) {
            Some(i) if steps == 0 => {
                list.remove(i);
            }
            Some(i) => {
                if let Some(entry) = list.get_mut(i) {
                    entry.1 = steps;
                }
            }
            None if steps > 0 => list.push((Arc::downgrade(state), steps)),
            None => {}
        }
    }

    fn take(list: &mut Vec<(Weak<Project>, u32)>, state: &Arc<Project>) -> u32 {
        match Self::position(list, state) {
            Some(i) => list.remove(i).1,
            None => 0,
        }
    }

    /// The KDM state steps of the undo entry holding `state`.
    pub fn undo_steps(&self, state: &Arc<Project>) -> u32 {
        Self::position(&self.undo, state).and_then(|i| self.undo.get(i)).map_or(0, |e| e.1)
    }

    /// The KDM state steps of the redo entry holding `state`.
    pub fn redo_steps(&self, state: &Arc<Project>) -> u32 {
        Self::position(&self.redo, state).and_then(|i| self.redo.get(i)).map_or(0, |e| e.1)
    }

    pub(crate) fn set_undo(&mut self, state: &Arc<Project>, steps: u32) {
        Self::put(&mut self.undo, state, steps);
    }

    pub(crate) fn add_undo(&mut self, state: &Arc<Project>, steps: u32) {
        if steps > 0 {
            let total = self.undo_steps(state).saturating_add(steps);
            Self::put(&mut self.undo, state, total);
        }
    }

    pub(crate) fn take_undo(&mut self, state: &Arc<Project>) -> u32 {
        Self::take(&mut self.undo, state)
    }

    pub(crate) fn set_redo(&mut self, state: &Arc<Project>, steps: u32) {
        Self::put(&mut self.redo, state, steps);
    }

    pub(crate) fn take_redo(&mut self, state: &Arc<Project>) -> u32 {
        Self::take(&mut self.redo, state)
    }

    /// The KDM state holds the steps of no entry any more.
    pub(crate) fn lose(&mut self) {
        self.undo.iter_mut().chain(&mut self.redo).for_each(|entry| entry.1 = Self::LOST);
    }

    /// The steps of the entry holding `state` in a project edited live: every entry is worth one at
    /// least there ([`History::hold`]).
    fn worth(list: &[(Weak<Project>, u32)], state: &Arc<Project>) -> usize {
        let steps = Self::position(list, state).and_then(|i| list.get(i)).map_or(1, |entry| entry.1);
        if steps == Self::LOST { 1 } else { steps as usize }
    }

    /// Notes a change of this scope, or a redone step, that waits for the server: the numbers it
    /// has, and whether an undo group is open. Answers the undo steps the KDM state made of it: none
    /// where it joined the group's.
    pub(crate) fn waits(&mut self, (first, last): (u64, u64), grouping: bool) -> u32 {
        if std::mem::replace(&mut self.joins, grouping)
            && grouping
            && let Some(step) = self.waiting.last_mut()
        {
            step.1 = last;
            return 0;
        }
        self.waiting.push((first, last));
        1
    }

    /// The KDM state took back its last `steps` undo steps.
    pub(crate) fn took_back(&mut self, steps: usize) {
        self.waiting.truncate(self.waiting.len().saturating_sub(steps));
    }

    /// The KDM state's undo group ended.
    pub(crate) fn group_ended(&mut self) {
        self.joins = false;
    }

    /// The KDM state's steps are not those of the entries any more; a lost one stays lost.
    pub(crate) fn clear_undo(&mut self) {
        self.undo.retain(|entry| entry.1 == Self::LOST);
    }

    pub(crate) fn clear_redo(&mut self) {
        self.redo.retain(|entry| entry.1 == Self::LOST);
    }
}

/// Where the undo line stood before a command ran ([`History::mark`]), for the KDM bridge to find
/// the steps the command pushed. It holds the states, so none is freed (and its address reused)
/// while the command runs.
#[derive(Clone)]
pub(crate) struct HistoryMark {
    undo: Vec<Arc<Project>>,
}

/// A line of states that grows from another state of the history.
#[derive(Clone)]
pub struct Branch {
    /// The state the branch grows from.
    pub parent: Arc<Project>,
    /// The branch's states in order: (label of the step that made it, state).
    pub steps: Vec<(String, Arc<Project>)>,
}

/// One state of the history tree (`edit.history.list`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryNode {
    /// Position in the listing (depth-first, the working line's continuation first).
    pub index: usize,
    /// Stable id of the state while the history keeps it.
    pub id: String,
    /// The step that made this state ([`ROOT_LABEL`] for the oldest).
    pub label: String,
    /// Index of the state it was made from.
    pub parent: Option<usize>,
    /// Branch nesting (0 = the working line).
    pub depth: usize,
    /// The current state.
    pub current: bool,
    /// On the working line (Undo / Redo walk it).
    pub line: bool,
    /// On the working line after the current state (Redo reaches it).
    pub future: bool,
}

fn key(p: &Arc<Project>) -> usize {
    Arc::as_ptr(p) as usize
}

/// Id of a state (its address while the history holds it).
pub fn state_id(p: &Arc<Project>) -> String {
    format!("s{:x}", key(p))
}

/// The whole tree as an arena (internal).
struct Arena {
    label: Vec<String>,
    state: Vec<Arc<Project>>,
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    /// Index of each working-line state, oldest first, and the current state's position in it.
    line: Vec<usize>,
    current: usize,
}

impl Arena {
    fn build(h: &History, current: &Arc<Project>) -> Arena {
        let mut a = Arena { label: vec![], state: vec![], parent: vec![], children: vec![], line: vec![], current: 0 };
        let add = |a: &mut Arena, label: String, st: Arc<Project>, parent: Option<usize>| {
            let i = a.state.len();
            a.label.push(label);
            a.state.push(st);
            a.parent.push(parent);
            a.children.push(vec![]);
            if let Some(p) = parent {
                a.children[p].push(i);
            }
            i
        };
        // The working line: undo states, the current state, then the redo states.
        let mut prev: Option<usize> = None;
        let mut next_label = ROOT_LABEL.to_string();
        for (label, st) in &h.undo {
            let i = add(&mut a, std::mem::take(&mut next_label), st.clone(), prev);
            a.line.push(i);
            prev = Some(i);
            next_label = label.clone();
        }
        let cur = add(&mut a, next_label, current.clone(), prev);
        a.line.push(cur);
        a.current = cur;
        prev = Some(cur);
        for (label, st) in h.redo.iter().rev() {
            let i = add(&mut a, label.clone(), st.clone(), prev);
            a.line.push(i);
            prev = Some(i);
        }
        // Branches, attached to whichever state they grow from (branches of branches need the
        // parent branch first, hence the passes). Orphans (their state was dropped) are skipped.
        let mut index: HashMap<usize, usize> = a.state.iter().enumerate().map(|(i, s)| (key(s), i)).collect();
        let mut pending: Vec<&Branch> = h.branches.iter().collect();
        loop {
            let before = pending.len();
            pending.retain(|b| {
                let Some(&p) = index.get(&key(&b.parent)) else { return true };
                let mut prev = p;
                for (label, st) in &b.steps {
                    if index.contains_key(&key(st)) {
                        // Already in the tree (shared state): continue from it.
                        prev = index[&key(st)];
                        continue;
                    }
                    let i = add(&mut a, label.clone(), st.clone(), Some(prev));
                    index.insert(key(st), i);
                    prev = i;
                }
                false
            });
            if pending.is_empty() || pending.len() == before {
                break;
            }
        }
        a
    }

    fn on_line(&self) -> Vec<bool> {
        let mut v = vec![false; self.state.len()];
        for &i in &self.line {
            v[i] = true;
        }
        v
    }

    /// Depth-first listing: the working line's child first, then branches in creation order.
    fn listing(&self) -> Vec<HistoryNode> {
        let on_line = self.on_line();
        let pos_in_line: HashMap<usize, usize> = self.line.iter().enumerate().map(|(k, &i)| (i, k)).collect();
        let cur_pos = pos_in_line[&self.current];
        let mut out: Vec<HistoryNode> = vec![];
        let mut order: HashMap<usize, usize> = HashMap::new();
        // (node, depth)
        let mut stack: Vec<(usize, usize)> = vec![(self.line[0], 0)];
        while let Some((n, depth)) = stack.pop() {
            order.insert(n, out.len());
            let line = on_line[n];
            out.push(HistoryNode {
                index: out.len(),
                id: state_id(&self.state[n]),
                label: self.label[n].clone(),
                parent: self.parent[n].and_then(|p| order.get(&p).copied()),
                depth,
                current: n == self.current,
                line,
                future: line && pos_in_line[&n] > cur_pos,
            });
            // Push in reverse so the first child pops first; the line child continues at the
            // same depth, branch children one deeper; a branch's own continuation (its first
            // child) stays at the branch's depth.
            for (k, &c) in self.children[n].iter().enumerate().rev() {
                let cont = if line { on_line[c] } else { k == 0 };
                stack.push((c, if cont { depth } else { depth + 1 }));
            }
        }
        out
    }
}

impl History {
    /// Record a new step made from `before`: the redo line (if any) is kept as a branch.
    pub fn record(&mut self, label: &str, before: Arc<Project>, levels: usize) {
        self.abandon_redo(&before);
        self.undo.push((label.to_string(), before.clone()));
        self.merge_key = None;
        self.key_moves.clear();
        self.trim(levels, &before);
    }

    /// Someone else changed the project, which was `was`: every state the lines and the branches hold
    /// lacks that change, so making one of them the project again would take it back. A step the KDM
    /// state holds nothing of (a history jump made its line) could be made again from its state
    /// alone: it is lost, and refused from here on ([`Session::step_refused`]). In a project edited
    /// live (`was`: none) the steps are the KDM state's own.
    pub(crate) fn others_changed(&mut self, was: Option<&Arc<Project>>) {
        if let Some(was) = was {
            let old: HashSet<*const Project> = self.old.iter().filter(|state| state.strong_count() > 0).map(Weak::as_ptr).collect();
            for (line, steps) in [(&self.undo, &mut self.kdm.undo), (&self.redo, &mut self.kdm.redo)] {
                let held: HashSet<*const Project> = steps.iter().map(|(state, _)| state.as_ptr()).collect();
                let mut next = was;
                for (_, state) in line.iter().rev() {
                    let at = Arc::as_ptr(state);
                    if !old.contains(&at) && !held.contains(&at) && !kdm_model::same_content(state, next) {
                        steps.push((Arc::downgrade(state), KdmSteps::LOST));
                    }
                    next = state;
                }
            }
        }
        let branches = self.branches.iter().flat_map(|branch| &branch.steps);
        self.old = self.undo.iter().chain(&self.redo).chain(branches).map(|(_, state)| Arc::downgrade(state)).collect();
    }

    /// How many KDM state steps the next undo (`undo`) or redo takes in a project edited live.
    pub(crate) fn worth(&self, undo: bool) -> usize {
        let (entries, steps) = if undo { (&self.undo, &self.kdm.undo) } else { (&self.redo, &self.kdm.redo) };
        entries.last().map_or(1, |(_, state)| KdmSteps::worth(steps, state))
    }

    /// In a project edited live, makes the entries worth the `undo` and `redo` steps its KDM state
    /// holds: the farthest ones lose what it let go, and are made up for where it holds more.
    pub(crate) fn hold(&mut self, undo: usize, redo: usize, project: &Arc<Project>) {
        for (entries, steps, depth) in [(&mut self.undo, &mut self.kdm.undo, undo), (&mut self.redo, &mut self.kdm.redo, redo)] {
            let mut held: usize = entries.iter().map(|(_, state)| KdmSteps::worth(steps, state)).sum();
            while held > depth
                && let Some((_, state)) = entries.first()
            {
                let (worth, over) = (KdmSteps::worth(steps, state), held - depth);
                if worth > over {
                    KdmSteps::put(steps, state, u32::try_from(worth - over).unwrap_or(1));
                    held = depth;
                } else {
                    entries.remove(0);
                    held -= worth;
                }
            }
            if held < depth {
                // A state of their own, by which they are worth one step each.
                let farthest = Arc::new(Project::clone(entries.first().map_or(project, |entry| &entry.1)));
                entries.splice(..0, std::iter::repeat_n(("Edit".to_owned(), farthest), depth - held));
            }
        }
    }

    /// The server accepted the changes up to number `end` of a project edited live, whose KDM state
    /// held `depth` undo steps. It makes one step of those that waited and are accepted whole, and
    /// parts the one that goes on past `end`: a drag that an agent's change parted is one step again,
    /// and one accepted in the middle is two. Each entry keeps the count of its own steps, so that an
    /// Undo takes none of the entry below; one whose steps went into a later entry's leaves.
    pub(crate) fn accepted(&mut self, end: u64, depth: usize) {
        let waiting = &mut self.kdm.waiting;
        waiting.drain(..waiting.len().saturating_sub(depth));
        let whole = waiting.iter().take_while(|step| step.1 <= end).count();
        let parted = waiting.get(whole).is_some_and(|step| step.0 <= end);
        let joined = whole + usize::from(parted);
        // The entries of the steps, from the newest: how many of its steps wait, and what it is worth.
        let mut step = waiting.len();
        let mut entries: Vec<(usize, u32)> = vec![];
        for (at, (_, state)) in self.undo.iter().enumerate().rev() {
            if step == 0 {
                break;
            }
            let worth = KdmSteps::worth(&self.kdm.undo, state);
            let from = step.saturating_sub(worth);
            let goes = whole.saturating_sub(from).min(step - from);
            let comes = usize::from((from..step).contains(&joined.wrapping_sub(1)));
            entries.push((at, u32::try_from(worth - goes + comes).unwrap_or(1)));
            step = from;
        }
        for (at, worth) in entries {
            if worth == 0 {
                self.undo.remove(at);
            } else if let Some((_, state)) = self.undo.get(at) {
                KdmSteps::put(&mut self.kdm.undo, state, worth);
            }
        }
        self.kdm.waiting.drain(..whole);
        if parted && let Some(step) = self.kdm.waiting.first_mut() {
            step.0 = end + 1;
        }
        self.kdm.joins &= !self.kdm.waiting.is_empty();
    }

    /// Others' changes went in under the ones that wait. `changes` gives the number each of this scope's
    /// had and the one it has now, none where nothing is left of it. A step with nothing left is gone:
    /// its entry is worth one less, and leaves when that was all of it; every other entry keeps its
    /// steps. `redo`: whether an undone step is gone. Which one, the KDM state does not say: each counts
    /// as one. Answers whether a step that waited is gone.
    pub(crate) fn carried_over(&mut self, changes: &[(u64, Option<u64>)], redo: bool) -> bool {
        let steps: Vec<Option<(u64, u64)>> = self
            .kdm
            .waiting
            .iter()
            .map(|(first, last)| {
                let left = changes.iter().filter(|(was, _)| (first..=last).contains(&was)).filter_map(|(_, now)| *now);
                left.fold(None, |step, now| Some(step.map_or((now, now), |(first, _)| (first, now))))
            })
            .collect();
        let mut step = steps.len();
        for at in (0..self.undo.len()).rev() {
            let Some((_, state)) = self.undo.get(at).filter(|_| step > 0) else { break };
            let worth = KdmSteps::worth(&self.kdm.undo, state);
            let from = step.saturating_sub(worth);
            let gone = steps.get(from..step).map_or(0, |own| own.iter().filter(|left| left.is_none()).count());
            step = from;
            if gone == worth {
                self.undo.remove(at);
            } else if gone > 0 {
                KdmSteps::put(&mut self.kdm.undo, state, u32::try_from(worth - gone).unwrap_or(1));
            }
        }
        let waited = steps.len();
        self.kdm.waiting = steps.into_iter().flatten().collect();
        if redo {
            self.kdm.redo.iter_mut().for_each(|entry| entry.1 = 1);
        }
        self.kdm.waiting.len() < waited
    }

    /// Whether someone else changed the project after it was `state`, a state of the history.
    pub(crate) fn is_old(&self, state: &Arc<Project>) -> bool {
        self.old.iter().any(|w| w.strong_count() > 0 && std::ptr::eq(w.as_ptr(), Arc::as_ptr(state)))
    }

    /// [`History::is_old`] of the state `id` ([`HistoryNode::id`]) names.
    pub(crate) fn is_old_id(&self, id: &str) -> bool {
        self.old.iter().filter_map(Weak::upgrade).any(|state| state_id(&state) == id)
    }

    /// Whether the history holds a state that someone else's change came after.
    pub(crate) fn has_old(&self) -> bool {
        self.old.iter().any(|state| state.strong_count() > 0)
    }

    /// The other undo scope takes over at `project`; [`History::back`] finds what it changed.
    pub(crate) fn away(&mut self, project: &Arc<Project>) {
        self.left = (!self.undo.is_empty() || !self.redo.is_empty()).then(|| project.clone());
    }

    pub(crate) fn back(&mut self, project: &Arc<Project>) {
        if let Some(left) = self.left.take().filter(|left| !Arc::ptr_eq(left, project)) {
            self.others_changed(Some(&left));
        }
    }

    /// The steps of the entries are none of the KDM state's from here on: it is gone, or the working
    /// line is another. One that someone else's change came after is lost, and refused
    /// ([`Session::step_refused`]); any other goes by its snapshot.
    pub(crate) fn leave_steps(&mut self) {
        let old = |line: &[(String, Arc<Project>)]| {
            line.iter().filter(|(_, state)| self.is_old(state)).map(|(_, state)| (Arc::downgrade(state), KdmSteps::LOST)).collect()
        };
        self.kdm = KdmSteps { undo: old(&self.undo), redo: old(&self.redo), ..Default::default() };
    }

    /// What was changed since the project was `state` was not made: the step it began is gone, and the
    /// undone ones it had made a branch of are the next to redo again.
    pub(crate) fn not_made(&mut self, state: &Arc<Project>) {
        if let Some(at) = self.undo.iter().position(|(_, before)| Arc::ptr_eq(before, state)) {
            self.undo.truncate(at);
        }
        if self.redo.is_empty()
            && let Some(at) = self.branches.iter().rposition(|branch| Arc::ptr_eq(&branch.parent, state))
        {
            self.redo = self.branches.remove(at).steps.into_iter().rev().collect();
        }
        self.merge_key = None;
        self.key_moves.clear();
    }

    /// Where the undo line stands now, for [`History::pushed_since`].
    pub(crate) fn mark(&self) -> HistoryMark {
        HistoryMark { undo: self.undo.iter().map(|(_, p)| p.clone()).collect() }
    }

    /// The undo line's indexes of the steps pushed since `mark` that are still on it: the entries
    /// at its end whose states the line did not hold then (empty if none was pushed, or every one
    /// was folded away or popped again). At the undo limit a push drops the oldest entry, so the
    /// line's length alone would not tell.
    pub(crate) fn pushed_since(&self, mark: &HistoryMark) -> std::ops::Range<usize> {
        let old: HashSet<usize> = mark.undo.iter().map(key).collect();
        let mut start = self.undo.len();
        while start > 0 && self.undo.get(start - 1).is_some_and(|(_, p)| !old.contains(&key(p))) {
            start -= 1;
        }
        start..self.undo.len()
    }

    /// Keep the undone states as a branch growing from `from` (the state a new step starts from).
    pub fn abandon_redo(&mut self, from: &Arc<Project>) {
        if self.redo.is_empty() {
            return;
        }
        // The redo line becomes a branch, which the KDM state never steps through.
        self.kdm.clear_redo();
        let steps: Vec<(String, Arc<Project>)> = self.redo.drain(..).rev().collect();
        self.branches.push(Branch { parent: from.clone(), steps });
    }

    /// Apply the undo-levels limit: keep the nearest past and future states on the working
    /// line, drop branches whose parents were removed, and bound branch states separately.
    pub fn trim(&mut self, levels: usize, current: &Arc<Project>) {
        let levels = levels.max(1);
        if self.undo.len() > levels {
            let extra = self.undo.len() - levels;
            self.undo.drain(..extra);
        }
        if self.redo.len() > levels {
            // The next redo is last: discard the farthest future states first.
            let extra = self.redo.len() - levels;
            self.redo.drain(..extra);
        }
        // Orphans from truncated line states must not consume the reachable branch budget.
        self.prune(current);
        while self.branch_states() > levels && !self.branches.is_empty() {
            self.branches.remove(0);
            // Removing a parent branch also removes its descendants before counting again.
            self.prune(current);
        }
    }

    /// Drop branches whose parent state is no longer in the history (`current` = the current
    /// state, which the history doesn't store).
    pub fn prune(&mut self, current: &Arc<Project>) {
        if self.branches.is_empty() {
            return;
        }
        let mut live: std::collections::HashSet<usize> = self.undo.iter().chain(self.redo.iter()).map(|(_, p)| key(p)).collect();
        live.insert(key(current));
        let mut keep = vec![false; self.branches.len()];
        loop {
            let mut changed = false;
            for (i, b) in self.branches.iter().enumerate() {
                if !keep[i] && live.contains(&key(&b.parent)) {
                    keep[i] = true;
                    live.extend(b.steps.iter().map(|(_, p)| key(p)));
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut k = keep.into_iter();
        self.branches.retain(|_| k.next().unwrap_or(false));
    }

    /// Drop everything (Edit ▸ Purge ▸ Undo, New / Open Project).
    pub fn clear(&mut self) {
        *self = History::default();
    }

    /// The history as a tree, given the current state.
    pub fn tree(&self, current: &Arc<Project>) -> Vec<HistoryNode> {
        Arena::build(self, current).listing()
    }

    /// Number of states on branches (not on the working line).
    pub fn branch_states(&self) -> usize {
        self.branches.iter().map(|b| b.steps.len()).sum()
    }
}

impl Session {
    /// The undo history as a tree (the History panel, `edit.history.list`).
    pub fn history_tree(&self) -> Vec<HistoryNode> {
        self.history.tree(&self.project)
    }

    /// Jump to any state of the history (`id` from [`HistoryNode::id`]), including states on
    /// other branches: the path to it becomes the working line (its undone continuation the
    /// redo line), and the line left behind is kept as a branch. Returns false for an unknown
    /// id.
    pub fn goto_history(&mut self, id: &str) -> bool {
        let a = Arena::build(&self.history, &self.project);
        let Some(target) = a.state.iter().position(|s| state_id(s) == id) else { return false };
        if target == a.current {
            return true;
        }
        let on_line = a.on_line();
        // Path root → target.
        let mut path = vec![target];
        while let Some(p) = a.parent[*path.last().unwrap_or(&target)] {
            path.push(p);
        }
        path.reverse();
        // Continue past the target: the working line where it runs on, else each branch's own
        // continuation (its first child).
        let mut new_line = path.clone();
        let mut n = target;
        loop {
            let kids = &a.children[n];
            let next = if on_line[n] { kids.iter().copied().find(|&c| on_line[c]) } else { kids.first().copied() };
            match next {
                Some(c) => {
                    new_line.push(c);
                    n = c;
                }
                None => break,
            }
        }
        let mut in_new = vec![false; a.state.len()];
        for &i in &new_line {
            in_new[i] = true;
        }
        // Every state off the new line goes into branches: a chain per first child, the other
        // children starting branches of their own.
        fn chain(a: &Arena, start: usize, parent: usize, in_new: &[bool], out: &mut Vec<Branch>) {
            let mut steps = vec![];
            let mut n = start;
            let mut extra: Vec<(usize, usize)> = vec![];
            loop {
                steps.push((a.label[n].clone(), a.state[n].clone()));
                let kids: Vec<usize> = a.children[n].iter().copied().filter(|&c| !in_new[c]).collect();
                let Some((&first, rest)) = kids.split_first() else { break };
                extra.extend(rest.iter().map(|&c| (c, n)));
                n = first;
            }
            out.push(Branch { parent: a.state[parent].clone(), steps });
            for (c, p) in extra {
                chain(a, c, p, in_new, out);
            }
        }
        let mut branches = vec![];
        for &n in &new_line {
            for &c in &a.children[n] {
                if !in_new[c] {
                    chain(&a, c, n, &in_new, &mut branches);
                }
            }
        }
        let k = new_line.iter().position(|&i| i == target).unwrap_or(0);
        let undo: Vec<(String, Arc<Project>)> = (0..k).map(|i| (a.label[new_line[i + 1]].clone(), a.state[new_line[i]].clone())).collect();
        let redo: Vec<(String, Arc<Project>)> = new_line[k + 1..].iter().rev().map(|&i| (a.label[i].clone(), a.state[i].clone())).collect();
        self.project = a.state[target].clone();
        self.history.undo = undo;
        self.history.redo = redo;
        self.history.branches = branches;
        self.history.merge_key = None;
        self.history.key_moves.clear();
        // The working line is a new one: none of its steps is one of the KDM state's, and the jump
        // itself is replicated as one change (`kdm_bridge`).
        self.history.leave_steps();
        self.history.jumped = true;
        self.sanitize_state();
        self.bump();
        true
    }
}
