//! Which items of the playlist have been on screen lately, by the version of the state that said
//! so: what a page that is a moment behind may still take for the item on screen.
//!
//! A page aims Next at its open item, which is the item on screen as far as it knows. Pressed
//! again before the page has heard that the show went on into the next item (or as another page
//! moved it there), it is aimed at the item just left, and carried out as it stands it would
//! start that one again. The server knows what each page has been sent and has received
//! ([`super::server::Caller::seen`]); an aim at an item that was on screen at that version or
//! since means the show, and goes on from the item on screen now. An aim at any other item is one
//! really opened on the page, and starts it. The pictures, videos and media playlists on the Media
//! layer are kept the same way, by their own ids: one that has just come off isn't put on again.

use std::collections::VecDeque;

use sp_model::Uuid;

/// Changes of the item on screen kept: far more than happen while a page catches up.
const MOST: usize = 64;

/// The item on screen (its `uid`; `None` for something from outside the playlist, or nothing
/// yet), each with the first version of the state it was on screen at.
#[derive(Default)]
pub struct ItemsUp(VecDeque<(u64, Option<Uuid>)>);

impl ItemsUp {
    /// `item` is on screen as of `version`.
    pub fn note(&mut self, version: u64, item: Option<Uuid>) {
        // Remote Control switched off and on: its versions count from 1 again.
        if self.0.back().is_some_and(|(last, _)| *last > version) {
            self.0.clear();
        }
        if self.0.back().is_some_and(|(_, last)| *last == item) {
            return;
        }
        if self.0.len() == MOST {
            self.0.pop_front();
        }
        self.0.push_back((version, item));
    }

    /// Whether `item` was on screen at the version `seen`, or has been since.
    pub fn since(&self, seen: u64, item: Uuid) -> bool {
        let Some(then) = self.0.iter().rposition(|(version, _)| *version <= seen) else { return false };
        self.0.range(then..).any(|(_, up)| *up == Some(item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_counts_from_the_version_the_page_has_seen() {
        let [alpha, beta, gamma] = [1, 2, 3].map(Uuid::from_u128);
        let mut up = ItemsUp::default();
        assert!(!up.since(5, alpha), "nothing noted yet");
        up.note(2, Some(alpha));
        up.note(4, Some(alpha));
        up.note(5, Some(beta));
        // Beta left again before a state with it was published.
        up.note(6, Some(gamma));
        up.note(6, None);
        assert!(!up.since(1, alpha), "from before anything known");
        assert!(up.since(4, alpha) && up.since(4, beta) && up.since(4, gamma));
        assert!(!up.since(5, alpha), "the page has seen Beta: Alpha was opened on it");
        assert!(up.since(5, beta) && up.since(5, gamma));
        assert!(!up.since(6, gamma), "and has seen that something from outside the playlist is up");
        up.note(1, Some(beta));
        assert!(!up.since(9, gamma), "another start of the server counts anew");
        assert!(up.since(1, beta));
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut up = ItemsUp::default();
        for n in 0..200 {
            up.note(n, Some(Uuid::from_u128(u128::from(n))));
        }
        assert_eq!(up.0.len(), MOST);
        assert!(!up.since(100, Uuid::from_u128(100)), "too long ago to know: the aim stands");
        assert!(up.since(190, Uuid::from_u128(195)));
    }
}
