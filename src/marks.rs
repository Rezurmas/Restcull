//! Batch changes of the user's marks (star rating, reject, colour label, pick) in one transaction.
//! Every change reports the state before and after, which is what the UI's undo/redo stack replays.
//!
//! Rules that keep the three axes consistent (as in Lightroom: a rejected photo is not picked):
//! * setting rating -1 (reject) clears the pick unless the same change sets `pick` explicitly;
//! * setting `pick = true` clears a reject (rating -1 -> none) unless the same change sets the rating.
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub id: i64,
    /// -1 = rejected, 0 = clear, 1..=5 stars; absent = unchanged
    pub rating: Option<i64>,
    /// one of `xmp::LABELS`, "" = clear; absent = unchanged
    pub label: Option<String>,
    pub pick: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub rating: Option<i64>,
    pub label: Option<String>,
    pub pick: bool,
}

#[derive(Debug, Serialize)]
pub struct Delta {
    pub id: i64,
    pub before: State,
    pub after: State,
}

pub const MAX_CHANGES: usize = 50_000;

fn load(c: &Connection, id: i64) -> rusqlite::Result<Option<State>> {
    c.query_row(
        "SELECT rating, label, pick FROM photos WHERE id=?1 AND status='ok'",
        params![id],
        |r| {
            Ok(State {
                rating: r.get(0)?,
                label: r.get(1)?,
                pick: r.get::<_, i64>(2)? != 0,
            })
        },
    )
    .optional()
}

/// Validates a change and returns the new state. Err for invalid values (nothing is written then).
pub fn next_state(cur: &State, ch: &Change) -> Result<State, String> {
    let mut s = cur.clone();
    if let Some(r) = ch.rating {
        if !(-1..=5).contains(&r) {
            return Err(format!("photo {}: rating must be in the range -1..5", ch.id));
        }
        s.rating = if r == 0 { None } else { Some(r) };
        if r == -1 && ch.pick.is_none() {
            s.pick = false;
        }
    }
    if let Some(l) = &ch.label {
        s.label = if l.is_empty() {
            None
        } else {
            Some(
                crate::xmp::normalize_label(l)
                    .ok_or_else(|| format!("photo {}: unknown label {l:?}", ch.id))?
                    .to_string(),
            )
        };
    }
    if let Some(p) = ch.pick {
        s.pick = p;
        if p && ch.rating.is_none() && s.rating == Some(-1) {
            s.rating = None;
        }
    }
    Ok(s)
}

/// Applies all changes atomically. Unknown or no longer present photos are skipped (not an error:
/// a photo may have been moved by an export in the meantime); invalid values reject the whole batch.
pub fn apply(c: &mut Connection, changes: &[Change]) -> Result<Vec<Delta>, String> {
    if changes.len() > MAX_CHANGES {
        return Err(format!("at most {MAX_CHANGES} changes at once"));
    }
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(changes.len());
    for ch in changes {
        let Some(before) = load(&tx, ch.id).map_err(|e| e.to_string())? else {
            continue;
        };
        let after = next_state(&before, ch)?;
        if after != before {
            tx.execute(
                "UPDATE photos SET rating=?2, label=?3, pick=?4 WHERE id=?1",
                params![ch.id, after.rating, after.label, after.pick as i64],
            )
            .map_err(|e| e.to_string())?;
        }
        out.push(Delta { id: ch.id, before, after });
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(rating: Option<i64>, label: Option<&str>, pick: bool) -> State {
        State { rating, label: label.map(String::from), pick }
    }
    fn ch(id: i64, rating: Option<i64>, label: Option<&str>, pick: Option<bool>) -> Change {
        Change { id, rating, label: label.map(String::from), pick }
    }

    #[test]
    fn rules_between_axes() {
        let picked = st(Some(3), None, true);
        // reject clears the pick
        assert_eq!(next_state(&picked, &ch(1, Some(-1), None, None)).unwrap(), st(Some(-1), None, false));
        // picking a rejected photo clears the reject
        let rej = st(Some(-1), Some("Red"), false);
        assert_eq!(next_state(&rej, &ch(1, None, None, Some(true))).unwrap(), st(None, Some("Red"), true));
        // explicit values in the same change win (used by undo to restore any state)
        assert_eq!(next_state(&picked, &ch(1, Some(-1), None, Some(true))).unwrap(), st(Some(-1), None, true));
        // 0 clears the rating, "" clears the label, labels are normalised
        assert_eq!(next_state(&st(Some(4), Some("Blue"), false), &ch(1, Some(0), Some(""), None)).unwrap(), st(None, None, false));
        assert_eq!(next_state(&st(None, None, false), &ch(1, None, Some("green"), None)).unwrap().label.as_deref(), Some("Green"));
        assert!(next_state(&picked, &ch(1, Some(6), None, None)).is_err());
        assert!(next_state(&picked, &ch(1, None, Some("Orange"), None)).is_err());
    }

    #[test]
    fn batch_is_atomic_and_reports_before_after() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE photos(id INTEGER PRIMARY KEY, status TEXT NOT NULL DEFAULT 'ok', rating INTEGER,
             label TEXT, pick INTEGER NOT NULL DEFAULT 0);
             INSERT INTO photos(id, rating) VALUES (1, NULL), (2, 5), (3, NULL);
             UPDATE photos SET status='moved' WHERE id=3;",
        )
        .unwrap();
        let d = apply(&mut c, &[ch(1, Some(4), Some("Red"), None), ch(2, Some(-1), None, None), ch(3, Some(1), None, None), ch(9, Some(1), None, None)]).unwrap();
        assert_eq!(d.len(), 2); // 3 is moved, 9 does not exist
        assert_eq!(d[0].before, st(None, None, false));
        assert_eq!(d[0].after, st(Some(4), Some("Red"), false));
        assert_eq!(d[1].after.rating, Some(-1));
        // one invalid value: nothing from the batch is written
        assert!(apply(&mut c, &[ch(1, Some(2), None, None), ch(2, Some(9), None, None)]).is_err());
        let r: Option<i64> = c.query_row("SELECT rating FROM photos WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(r, Some(4));
        // undo = applying the "before" states
        let undo: Vec<Change> = d.iter().map(|x| Change { id: x.id, rating: Some(x.before.rating.unwrap_or(0)), label: Some(x.before.label.clone().unwrap_or_default()), pick: Some(x.before.pick) }).collect();
        apply(&mut c, &undo).unwrap();
        let back: (Option<i64>, Option<String>) = c.query_row("SELECT rating, label FROM photos WHERE id=2", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(back, (Some(5), None));
    }
}
