//! Keyed rows that keep their place, so views keep their state and
//! animations instead of reloading. A port of `Lists.js`.
//!
//! In QML the rows were a `ListModel` of `{key, leaving}`; here they are a
//! `Vec<Row>` the view keeps, with one entity or animation state per key.

/// A row of a synced list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    /// Its key went away: the view animates it out, then calls
    /// [`remove_left`].
    pub leaving: bool,
}

impl Row {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            leaving: false,
        }
    }
}

/// Brings `rows` in line with `keys` by moving and inserting rows. Rows
/// that stay keep their place in the vector's identity sense: the same key
/// keeps its row. Rows whose key went away stay with `leaving` set, so they
/// can animate out and be removed by [`remove_left`] when done; a key that
/// comes back before then stays put.
pub fn sync<K: AsRef<str>>(rows: &mut Vec<Row>, keys: &[K]) {
    for row in rows.iter_mut() {
        row.leaving = !keys.iter().any(|key| key.as_ref() == row.key);
    }
    // Live rows in the order of `keys`; leaving rows keep their place among
    // them.
    let mut at = 0;
    for key in keys {
        let key = key.as_ref();
        while at < rows.len() && rows[at].leaving {
            at += 1;
        }
        match rows[at..].iter().position(|row| row.key == key) {
            None => rows.insert(at, Row::new(key)),
            Some(0) => {}
            Some(offset) => {
                let row = rows.remove(at + offset);
                rows.insert(at, row);
            }
        }
        at += 1;
    }
}

/// Removes the row with `key` if it is still leaving.
pub fn remove_left(rows: &mut Vec<Row>, key: &str) {
    if let Some(index) = rows.iter().position(|row| row.key == key && row.leaving) {
        rows.remove(index);
    }
}

/// What makes a bubble the same bubble across snapshots: a keyed
/// replacement keeps it, a new view does not.
pub fn bubble_key(bubble: &mochi_protocol::Bubble) -> String {
    let key = bubble
        .key
        .clone()
        .unwrap_or_else(|| format!("#{}", bubble.id));
    format!("{}/{}/{}", bubble.module, key, bubble.view)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(rows: &[Row]) -> String {
        rows.iter()
            .map(|row| {
                if row.leaving {
                    format!("{}-", row.key)
                } else {
                    row.key.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn synced(steps: &[&[&str]]) -> Vec<String> {
        let mut rows = Vec::new();
        steps
            .iter()
            .map(|keys| {
                sync(&mut rows, keys);
                show(&rows)
            })
            .collect()
    }

    // The expected strings come from running Lists.js under Node on a
    // ListModel stand-in with the same steps; see
    // docs/gpui-port/reports/W0-D.md.

    #[test]
    fn sync_inserts_moves_and_keeps_leaving_rows() {
        assert_eq!(
            synced(&[
                &["a", "b", "c"],
                &["c", "a"],
                &["c", "d", "a"],
                &["b", "c"],
                &[]
            ]),
            vec!["a b c", "c a b-", "c d a b-", "b c d- a-", "b- c- d- a-"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_key_that_comes_back_stays_put() {
        assert_eq!(
            synced(&[&["a", "b", "c"], &["a", "c"], &["a", "b", "c"]]),
            vec!["a b c", "a b- c", "a b c"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn remove_left_takes_only_leaving_rows() {
        let mut rows = Vec::new();
        sync(&mut rows, &["a", "b"]);
        sync(&mut rows, &["b"]);
        remove_left(&mut rows, "b");
        assert_eq!(show(&rows), "a- b");
        remove_left(&mut rows, "a");
        assert_eq!(show(&rows), "b");
    }

    #[test]
    fn bubble_keys_use_the_key_or_the_id() {
        let mut bubble: mochi_protocol::Bubble = serde_json::from_value(serde_json::json!({
            "id": 7, "module": "media", "view": "Pill", "payload": {}, "area": "left"
        }))
        .unwrap_or_else(|e| panic!("bubble fixture: {e}"));
        assert_eq!(bubble_key(&bubble), "media/#7/Pill");
        bubble.key = Some("player".into());
        assert_eq!(bubble_key(&bubble), "media/player/Pill");
    }
}
