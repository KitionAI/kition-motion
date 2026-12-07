//! Older checkpoints keep their initial characters inside the style register. Leave those
//! characters in place. Each new scalar carries its original gap, and a deletion of an
//! original scalar carries its index. Both are ordinary positional edits on the body, so
//! concurrent first edits need no shared migration transaction, including for personal undo.
use std::collections::BTreeSet;

use kition_kit::kdm::{ObjectId, TextRun, Tx};
use serde_json::json;

use crate::KdmResult;

struct Character {
    ch: char,
    gap: usize,
    stored: Option<usize>,
}

fn characters(base: &str, runs: &[TextRun]) -> Vec<Character> {
    let mut deleted = BTreeSet::new();
    let mut inserted = Vec::new();
    let mut at = 0;
    for run in runs {
        let location = run.attributes.get("baseOffset").and_then(|v| v.as_i64()).unwrap_or(0);
        for ch in run.insert.chars() {
            if location < 0 {
                deleted.insert(!(location as usize));
            } else {
                inserted.push(Character { ch, gap: location as usize, stored: Some(at) });
            }
            at += 1;
        }
    }
    inserted.extend(base.chars().enumerate().filter(|(i, _)| !deleted.contains(i)).map(|(gap, ch)| Character { ch, gap, stored: None }));
    // The stable sort preserves SDK insertion order within each gap.
    inserted.sort_by_key(|c| (c.gap, c.stored.is_none()));
    inserted
}

pub(crate) fn read(base: &str, runs: &[TextRun]) -> String {
    if runs.is_empty() {
        return base.to_owned();
    }
    characters(base, runs).into_iter().map(|c| c.ch).collect()
}

pub(crate) fn edit(tx: &mut Tx<'_>, object: &ObjectId, base: &str, next: &str) -> KdmResult<()> {
    let chars = characters(base, &tx.text_delta(object, "text")?);
    let next: Vec<_> = next.chars().collect();
    let prefix = chars.iter().zip(&next).take_while(|(a, b)| a.ch == **b).count();
    let suffix = chars[prefix..].iter().rev().zip(next[prefix..].iter().rev()).take_while(|(a, b)| a.ch == **b).count();
    let end = chars.len() - suffix;
    let gap = chars.get(prefix).map_or_else(|| base.chars().count(), |c| c.gap);
    let mut at = chars[end..].iter().take_while(|c| c.gap == gap).find_map(|c| c.stored).unwrap_or(tx.text_len(object, "text")?);
    let mut physical = Vec::new();
    let mut removed = Vec::new();
    for c in &chars[prefix..end] {
        if let Some(i) = c.stored {
            physical.push(i);
        } else {
            removed.push(c.gap);
        }
    }
    physical.sort_unstable();
    for i in physical.into_iter().rev() {
        tx.text_delete(object, "text", i, 1)?;
        if i < at {
            at -= 1;
        }
    }
    let add: String = next[prefix..next.len() - suffix].iter().collect();
    if !add.is_empty() {
        tx.text_insert(object, "text", at, &add)?;
        tx.text_mark(object, "text", at, at + add.chars().count(), "baseOffset", json!(gap))?;
    }
    for i in removed {
        let last = tx.text_len(object, "text")?;
        tx.text_insert(object, "text", last, "\u{fffc}")?;
        tx.text_mark(object, "text", last, last + 1, "baseOffset", json!(!(i as i64)))?;
    }
    Ok(())
}
