//! The play queue: pure data and rules, no I/O.

use serde::{Deserialize, Serialize};

use crate::model::{Track, WatchTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// Where more tracks come from when the queue runs out (radio / autoplay).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// `next` continuation of the current watch playlist (radio pages, long playlists).
    pub continuation: Option<String>,
    /// Autoplay target YouTube suggests after a finite playlist.
    pub automix: Option<WatchTarget>,
}

impl Source {
    pub fn has_more(&self) -> bool {
        self.continuation.is_some() || self.automix.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub tracks: Vec<Track>,
    /// Index of the current track in `tracks`.
    pub current: Option<usize>,
    pub repeat: Repeat,
    pub source: Source,
    /// Bumped on every change, so observers can skip unchanged snapshots.
    pub version: u64,
}

impl Queue {
    pub fn current_track(&self) -> Option<&Track> {
        self.tracks.get(self.current?)
    }

    pub fn replace(&mut self, tracks: Vec<Track>, start: usize, source: Source) {
        self.current = (!tracks.is_empty()).then(|| start.min(tracks.len() - 1));
        self.tracks = tracks;
        self.source = source;
        self.bump();
    }

    /// Index after the current one, following repeat rules. `auto` is true when the
    /// current track ended by itself (repeat-one only applies then).
    pub fn peek_next(&self, auto: bool) -> Option<usize> {
        let cur = self.current?;
        if auto && self.repeat == Repeat::One {
            return Some(cur);
        }
        if cur + 1 < self.tracks.len() {
            Some(cur + 1)
        } else if self.repeat == Repeat::All && !self.tracks.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    pub fn advance(&mut self, auto: bool) -> Option<&Track> {
        let next = self.peek_next(auto)?;
        if Some(next) != self.current {
            self.current = Some(next);
            self.bump();
        }
        self.current_track()
    }

    /// Previous track; stays on the first one.
    pub fn back(&mut self) -> Option<&Track> {
        let cur = self.current?;
        let prev = if cur == 0 && self.repeat == Repeat::All {
            self.tracks.len() - 1
        } else {
            cur.saturating_sub(1)
        };
        if prev != cur {
            self.current = Some(prev);
            self.bump();
        }
        self.current_track()
    }

    pub fn jump(&mut self, index: usize) -> Option<&Track> {
        if index < self.tracks.len() {
            self.current = Some(index);
            self.bump();
        }
        self.current_track()
    }

    /// Insert right after the current track ("Play next").
    pub fn insert_next(&mut self, tracks: Vec<Track>) {
        let at = self.current.map_or(self.tracks.len(), |c| c + 1);
        self.tracks.splice(at..at, tracks);
        if self.current.is_none() && !self.tracks.is_empty() {
            self.current = Some(0);
        }
        self.bump();
    }

    pub fn append(&mut self, tracks: Vec<Track>) {
        self.tracks.extend(tracks);
        if self.current.is_none() && !self.tracks.is_empty() {
            self.current = Some(0);
        }
        self.bump();
    }

    /// Remove a track. Returns true when it was the current one (the caller then starts
    /// whatever is current now, if anything).
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.tracks.len() {
            return false;
        }
        self.tracks.remove(index);
        let was_current = self.current == Some(index);
        self.current = match self.current {
            _ if self.tracks.is_empty() => None,
            Some(c) if c > index => Some(c - 1),
            Some(c) if c == index => Some(c.min(self.tracks.len() - 1)),
            other => other,
        };
        self.bump();
        was_current
    }

    pub fn move_track(&mut self, from: usize, to: usize) {
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return;
        }
        let t = self.tracks.remove(from);
        self.tracks.insert(to, t);
        if let Some(c) = self.current {
            self.current = Some(if c == from {
                to
            } else if from < c && to >= c {
                c - 1
            } else if from > c && to <= c {
                c + 1
            } else {
                c
            });
        }
        self.bump();
    }

    /// Shuffle the tracks after the current one.
    pub fn shuffle_upcoming(&mut self, rng: &mut fastrand::Rng) {
        let start = self.current.map_or(0, |c| c + 1);
        if start < self.tracks.len() {
            rng.shuffle(&mut self.tracks[start..]);
            self.bump();
        }
    }

    pub fn clear(&mut self) {
        *self = Queue {
            repeat: self.repeat,
            version: self.version,
            ..Default::default()
        };
        self.bump();
    }

    /// Whether to fetch more from `source` now: few tracks left and no repeat-all.
    pub fn wants_more(&self) -> bool {
        self.repeat != Repeat::All && self.source.has_more() && self.current.is_some_and(|c| c + 3 >= self.tracks.len())
    }

    /// Append tracks fetched from the source, skipping ones already queued right before.
    pub fn extend_from_source(&mut self, tracks: Vec<Track>, source: Source) {
        let recent: Vec<String> = self.tracks.iter().rev().take(50).map(|t| t.video_id.clone()).collect();
        self.tracks.extend(tracks.into_iter().filter(|t| !recent.contains(&t.video_id)));
        self.source = source;
        self.bump();
    }

    pub fn set_repeat(&mut self, r: Repeat) {
        self.repeat = r;
        self.bump();
    }

    fn bump(&mut self) {
        self.version += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration_secs: None,
            thumbnails: vec![],
            explicit: false,
            like_status: None,
        }
    }
    fn ids(q: &Queue) -> Vec<&str> {
        q.tracks.iter().map(|t| t.video_id.as_str()).collect()
    }
    fn q(n: &[&str], cur: usize) -> Queue {
        let mut q = Queue::default();
        q.replace(n.iter().map(|x| t(x)).collect(), cur, Source::default());
        q
    }

    #[test]
    fn advance_and_repeat() {
        let mut q = q(&["a", "b"], 0);
        assert_eq!(q.advance(true).unwrap().video_id, "b");
        assert!(q.advance(true).is_none());
        q.set_repeat(Repeat::All);
        assert_eq!(q.advance(true).unwrap().video_id, "a");
        q.set_repeat(Repeat::One);
        assert_eq!(q.advance(true).unwrap().video_id, "a"); // ended by itself: repeat
        assert_eq!(q.advance(false).unwrap().video_id, "b"); // user pressed next: move on
    }

    #[test]
    fn back_stays_at_start() {
        let mut q = q(&["a", "b"], 1);
        assert_eq!(q.back().unwrap().video_id, "a");
        assert_eq!(q.back().unwrap().video_id, "a");
    }

    #[test]
    fn remove_adjusts_current() {
        let mut q = q(&["a", "b", "c"], 1);
        assert!(!q.remove(0));
        assert_eq!(q.current_track().unwrap().video_id, "b");
        assert!(q.remove(0)); // removing current: next becomes current
        assert_eq!(q.current_track().unwrap().video_id, "c");
        assert!(q.remove(0));
        assert_eq!(q.current, None);
    }

    #[test]
    fn move_keeps_current_track() {
        let mut q = q(&["a", "b", "c", "d"], 1);
        q.move_track(0, 3); // a after current
        assert_eq!(ids(&q), ["b", "c", "d", "a"]);
        assert_eq!(q.current_track().unwrap().video_id, "b");
        q.move_track(3, 0);
        assert_eq!(q.current_track().unwrap().video_id, "b");
        q.move_track(1, 3); // move current itself
        assert_eq!(q.current_track().unwrap().video_id, "b");
        assert_eq!(q.current, Some(3));
    }

    #[test]
    fn insert_next_and_append() {
        let mut q = q(&["a", "b"], 0);
        q.insert_next(vec![t("x")]);
        q.append(vec![t("z")]);
        assert_eq!(ids(&q), ["a", "x", "b", "z"]);
        let mut e = Queue::default();
        e.append(vec![t("a")]);
        assert_eq!(e.current, Some(0));
    }

    #[test]
    fn shuffle_keeps_played_part() {
        let mut q = q(&["a", "b", "c", "d", "e", "f"], 1);
        q.shuffle_upcoming(&mut fastrand::Rng::with_seed(7));
        assert_eq!(&ids(&q)[..2], ["a", "b"]);
        let mut rest: Vec<_> = ids(&q)[2..].to_vec();
        rest.sort();
        assert_eq!(rest, ["c", "d", "e", "f"]);
    }

    #[test]
    fn wants_more_near_end() {
        let mut q = q(&["a", "b", "c", "d", "e"], 0);
        q.source.continuation = Some("tok".into());
        assert!(!q.wants_more());
        q.jump(2);
        assert!(q.wants_more());
        q.extend_from_source(vec![t("e"), t("f")], Source::default());
        assert_eq!(ids(&q), ["a", "b", "c", "d", "e", "f"]); // duplicate "e" skipped
        assert!(!q.wants_more());
    }
}
