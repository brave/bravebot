//! The open-work list of a shared-goal board that opted in (TEAMBOARD-9).
//!
//! The list is the driver's: it assigns each item's id, holds its status and owner, and decides
//! every change from those, from counts and from the lengths of the words it was given. The words
//! of an item are a peer's and are carried, never read: nothing in this module compares, searches
//! or parses a title or a description, so no item can start a task, add a route or change what a
//! peer may call.
//!
//! One list is shared by the peers of one board behind one lock held by the caller, so a change is
//! decided and made in one step and two peers that name the same item cannot both win it.

use crate::label::Label;

/// The most items a list holds. A proposal past it is refused and the list is unchanged.
pub const MOST_ITEMS: usize = 64;

/// The most characters of an item's title.
pub const MOST_TITLE_CHARACTERS: usize = 120;

/// The most characters of an item's description.
pub const MOST_DESCRIPTION_CHARACTERS: usize = 1_000;

/// The word a record holds for an item nobody holds.
pub const OPEN: &str = "open";
/// The word a record holds for an item a peer claimed.
pub const CLAIMED: &str = "claimed";
/// The word a record holds for an item its owner completed.
pub const DONE: &str = "done";

/// Where an item stands. Only a change the driver makes from a peer's call moves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemStatus {
    Open,
    Claimed,
    Done,
}

impl ItemStatus {
    /// The word a record and a listing use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => OPEN,
            Self::Claimed => CLAIMED,
            Self::Done => DONE,
        }
    }

    fn named(word: &str) -> Option<Self> {
        match word {
            OPEN => Some(Self::Open),
            CLAIMED => Some(Self::Claimed),
            DONE => Some(Self::Done),
            _ => None,
        }
    }
}

/// One item of work: the driver's id, status and owner, and a peer's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    id: String,
    title: String,
    description: String,
    status: ItemStatus,
    /// The task id of the peer that holds or completed the item. Taken from the driver's knowledge
    /// of the caller and never from an argument.
    owner: Option<String>,
    /// The task id of the peer that proposed the item.
    proposer: String,
    /// The label the proposer's context gave the words.
    label: Label,
}

impl Item {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn status(&self) -> ItemStatus {
        self.status
    }

    pub fn owner(&self) -> Option<&str> {
        self.owner.as_deref()
    }

    pub fn proposer(&self) -> &str {
        &self.proposer
    }

    pub fn label(&self) -> Label {
        self.label
    }
}

/// Why a call on the list changed nothing. Each names only ids the driver assigned and numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The list already holds [`MOST_ITEMS`].
    Full,
    /// The title is empty or only space.
    NoTitle,
    /// The title has this many characters.
    TitleTooLong(usize),
    /// The description has this many characters.
    DescriptionTooLong(usize),
    /// The list holds no item with the id.
    Unknown,
    /// The item is claimed, by this task (which may be the caller).
    Taken(String),
    /// The item is done.
    AlreadyDone,
    /// The item is claimed by another task.
    NotOwner(String),
    /// The item is open, so there is no claim to release or complete.
    NotClaimed,
}

/// How many items stand in each status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub open: usize,
    pub claimed: usize,
    pub done: usize,
}

/// What the session record holds of an item: plain words. The label is not kept, because a record
/// is a file and cannot prove it; a restored item is labelled untrusted and public.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub owner: Option<String>,
    pub proposer: String,
}

/// The items of one board, in the order they were proposed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkList {
    items: Vec<Item>,
}

impl WorkList {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for item in &self.items {
            match item.status {
                ItemStatus::Open => counts.open += 1,
                ItemStatus::Claimed => counts.claimed += 1,
                ItemStatus::Done => counts.done += 1,
            }
        }
        counts
    }

    /// Add an open item proposed by the task `proposer` under `label`, and return the id the driver
    /// gave it. Nothing changes where the title is empty, a text is over its bound or the list is
    /// full. Only lengths are read.
    pub fn propose(
        &mut self,
        proposer: &str,
        title: &str,
        description: &str,
        label: Label,
    ) -> Result<&Item, Refusal> {
        if title.trim().is_empty() {
            return Err(Refusal::NoTitle);
        }
        let title_length = title.chars().count();
        if title_length > MOST_TITLE_CHARACTERS {
            return Err(Refusal::TitleTooLong(title_length));
        }
        let description_length = description.chars().count();
        if description_length > MOST_DESCRIPTION_CHARACTERS {
            return Err(Refusal::DescriptionTooLong(description_length));
        }
        if self.items.len() >= MOST_ITEMS {
            return Err(Refusal::Full);
        }
        self.items.push(Item {
            id: format!("item-{}", self.items.len() + 1),
            title: title.to_string(),
            description: description.to_string(),
            status: ItemStatus::Open,
            owner: None,
            proposer: proposer.to_string(),
            label,
        });
        Ok(&self.items[self.items.len() - 1])
    }

    fn item_mut(&mut self, id: &str) -> Result<&mut Item, Refusal> {
        self.items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or(Refusal::Unknown)
    }

    /// Give the open item `id` to the task `by`. A claimed item names its owner in the refusal, so
    /// of any number of tasks that name the same open item exactly one wins.
    pub fn claim(&mut self, id: &str, by: &str) -> Result<(), Refusal> {
        let item = self.item_mut(id)?;
        match (item.status, &item.owner) {
            (ItemStatus::Done, _) => Err(Refusal::AlreadyDone),
            (ItemStatus::Claimed, Some(owner)) => Err(Refusal::Taken(owner.clone())),
            _ => {
                item.status = ItemStatus::Claimed;
                item.owner = Some(by.to_string());
                Ok(())
            }
        }
    }

    /// The claimed item `id` where `by` is its owner, else the refusal.
    fn owned_by(&mut self, id: &str, by: &str) -> Result<&mut Item, Refusal> {
        let item = self.item_mut(id)?;
        match (item.status, &item.owner) {
            (ItemStatus::Done, _) => Err(Refusal::AlreadyDone),
            (ItemStatus::Open, _) => Err(Refusal::NotClaimed),
            (ItemStatus::Claimed, Some(owner)) if owner != by => {
                Err(Refusal::NotOwner(owner.clone()))
            }
            (ItemStatus::Claimed, _) => Ok(item),
        }
    }

    /// Give the item `id` back, where `by` holds it.
    pub fn release(&mut self, id: &str, by: &str) -> Result<(), Refusal> {
        let item = self.owned_by(id, by)?;
        item.status = ItemStatus::Open;
        item.owner = None;
        Ok(())
    }

    /// Finish the item `id`, where `by` holds it. The owner stays on it.
    pub fn complete(&mut self, id: &str, by: &str) -> Result<(), Refusal> {
        self.owned_by(id, by)?.status = ItemStatus::Done;
        Ok(())
    }

    /// Give back every item the task `owner` holds, and say how many. A done item keeps its owner.
    pub fn release_all(&mut self, owner: &str) -> usize {
        self.release_where(|held| held == owner)
    }

    /// Give back every claim whose owner `keeps` does not name.
    pub fn retain_claims(&mut self, keeps: impl Fn(&str) -> bool) -> usize {
        self.release_where(|held| !keeps(held))
    }

    fn release_where(&mut self, released: impl Fn(&str) -> bool) -> usize {
        let mut count = 0;
        for item in &mut self.items {
            if item.status == ItemStatus::Claimed && item.owner.as_deref().is_some_and(&released) {
                item.status = ItemStatus::Open;
                item.owner = None;
                count += 1;
            }
        }
        count
    }

    /// The list as the session record holds it.
    pub fn rows(&self) -> Vec<ItemRow> {
        self.items
            .iter()
            .map(|item| ItemRow {
                id: item.id.clone(),
                title: item.title.clone(),
                description: item.description.clone(),
                status: item.status.as_str().to_string(),
                owner: item.owner.clone(),
                proposer: item.proposer.clone(),
            })
            .collect()
    }

    /// The list a session record holds, as a resumed session reads it.
    ///
    /// The record can be edited, so the rows are checked as a proposal is: too many items, ids that
    /// are not `item-1`, `item-2`, ... in order, an empty title or a text over its bound restores
    /// an empty list. A status word outside the closed set restores `open`, and an item with a
    /// claim status and no owner restores `open`. A record is a file and cannot prove the label the
    /// words had, so every restored item is labelled untrusted and public.
    pub fn restored(rows: Vec<ItemRow>) -> Self {
        if rows.len() > MOST_ITEMS {
            return Self::default();
        }
        let mut items = Vec::new();
        for (at, row) in rows.into_iter().enumerate() {
            if row.id != format!("item-{}", at + 1)
                || row.title.trim().is_empty()
                || row.title.chars().count() > MOST_TITLE_CHARACTERS
                || row.description.chars().count() > MOST_DESCRIPTION_CHARACTERS
            {
                return Self::default();
            }
            let (status, owner) = match (ItemStatus::named(&row.status), row.owner) {
                (Some(ItemStatus::Claimed), Some(owner)) => (ItemStatus::Claimed, Some(owner)),
                (Some(ItemStatus::Done), owner) => (ItemStatus::Done, owner),
                _ => (ItemStatus::Open, None),
            };
            items.push(Item {
                id: row.id,
                title: row.title,
                description: row.description,
                status,
                owner,
                proposer: row.proposer,
                label: Label::untrusted_public(),
            });
        }
        Self { items }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn list_of(titles: &[&str]) -> WorkList {
        let mut list = WorkList::default();
        for title in titles {
            list.propose("peer-1", title, "", Label::trusted_public())
                .expect("a proposal");
        }
        list
    }

    /// TEAMBOARD-9. The driver numbers the items, so no peer picks an id and a claim names an item the
    /// way every peer reads it.
    ///
    /// Rejects: ids that skip or repeat, and counts that do not match the list.
    #[test]
    fn the_driver_numbers_the_items_in_order() {
        let list = list_of(&["a", "b", "c"]);
        let ids: Vec<&str> = list.items().iter().map(Item::id).collect();
        assert_eq!(ids, ["item-1", "item-2", "item-3"]);
        assert_eq!(
            list.counts(),
            Counts {
                open: 3,
                claimed: 0,
                done: 0
            }
        );
    }

    /// TEAMBOARD-9. The list is bounded and a refused proposal leaves it as it was, so a peer cannot
    /// grow the board's memory or half-write an item.
    ///
    /// Rejects: a title or description over its bound that is stored or clamped, a blank title that
    /// is stored, and a refusal that changes the list.
    #[test]
    fn a_proposal_over_a_bound_or_without_a_title_changes_nothing() {
        let mut list = list_of(&["a"]);
        let before = list.clone();
        let long_title = "t".repeat(MOST_TITLE_CHARACTERS + 1);
        let long_text = "d".repeat(MOST_DESCRIPTION_CHARACTERS + 1);
        let label = Label::trusted_public();
        assert_eq!(
            list.propose("p", &long_title, "", label).unwrap_err(),
            Refusal::TitleTooLong(MOST_TITLE_CHARACTERS + 1)
        );
        assert_eq!(
            list.propose("p", "t", &long_text, label).unwrap_err(),
            Refusal::DescriptionTooLong(MOST_DESCRIPTION_CHARACTERS + 1)
        );
        assert_eq!(
            list.propose("p", "  \n", "", label).unwrap_err(),
            Refusal::NoTitle
        );
        assert_eq!(list, before);
        // The bounds themselves are allowed.
        let at_bound = "t".repeat(MOST_TITLE_CHARACTERS);
        assert!(list.propose("p", &at_bound, "", label).is_ok());
    }

    /// TEAMBOARD-9. The list holds at most `MOST_ITEMS` items and the next proposal is refused with the
    /// list as it was.
    ///
    /// Rejects: a list that grows past its bound, and a refusal that drops or rewrites an item.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_list_holds_at_most_the_bound_and_refuses_the_next_without_changing_it() {
        let mut list = WorkList::default();
        for n in 0..MOST_ITEMS {
            list.propose("p", &format!("t{n}"), "", Label::trusted_public())
                .expect("within the bound");
        }
        let before = list.clone();
        assert_eq!(
            list.propose("p", "one more", "", Label::trusted_public())
                .unwrap_err(),
            Refusal::Full
        );
        assert_eq!(list, before);
    }

    /// TEAMBOARD-9. Of two peers claiming one item the second is told who holds it, so two peers never
    /// do the same work, and a refused claim changes nothing.
    ///
    /// Rejects: a second claim that takes the item over, a refusal that does not name the owner, and a
    /// claim on an item that does not exist that changes the list.
    #[test]
    fn a_second_claim_names_the_owner_and_changes_nothing() {
        let mut list = list_of(&["a"]);
        assert_eq!(list.claim("item-1", "peer-2"), Ok(()));
        let before = list.clone();
        assert_eq!(
            list.claim("item-1", "peer-3"),
            Err(Refusal::Taken("peer-2".into()))
        );
        assert_eq!(
            list.claim("item-1", "peer-2"),
            Err(Refusal::Taken("peer-2".into()))
        );
        assert_eq!(list.claim("item-9", "peer-3"), Err(Refusal::Unknown));
        assert_eq!(list, before);
    }

    /// TEAMBOARD-9. Only the holder releases or completes a claim, and a done item is final, so no
    /// peer undoes or finishes another's work.
    ///
    /// Rejects: a release or completion by a peer that is not the owner, a completion with no claim, and
    /// a done item that is claimed or released again.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn only_the_owner_releases_or_completes_and_completing_needs_the_claim() {
        let mut list = list_of(&["a"]);
        assert_eq!(list.complete("item-1", "peer-1"), Err(Refusal::NotClaimed));
        assert_eq!(list.release("item-1", "peer-1"), Err(Refusal::NotClaimed));
        list.claim("item-1", "peer-1").expect("claim");
        let before = list.clone();
        assert_eq!(
            list.release("item-1", "peer-2"),
            Err(Refusal::NotOwner("peer-1".into()))
        );
        assert_eq!(
            list.complete("item-1", "peer-2"),
            Err(Refusal::NotOwner("peer-1".into()))
        );
        assert_eq!(list, before);
        assert_eq!(list.complete("item-1", "peer-1"), Ok(()));
        assert_eq!(list.claim("item-1", "peer-2"), Err(Refusal::AlreadyDone));
        assert_eq!(list.release("item-1", "peer-1"), Err(Refusal::AlreadyDone));
        assert_eq!(list.items()[0].status(), ItemStatus::Done);
    }

    /// TEAMBOARD-9. A released item is open for any peer, so work its owner dropped is not lost.
    ///
    /// Rejects: a release that leaves the owner on the item, and an item that cannot be claimed again.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_release_reopens_the_item_for_another_claim() {
        let mut list = list_of(&["a"]);
        list.claim("item-1", "peer-1").expect("claim");
        list.release("item-1", "peer-1").expect("release");
        assert_eq!(list.items()[0].owner(), None);
        assert_eq!(list.claim("item-1", "peer-2"), Ok(()));
    }

    /// TEAMBOARD-9. A task that ends gives its open claims back and nothing else: finished work stays
    /// finished and another peer's claims stay theirs.
    ///
    /// Rejects: a done item that reopens, a release that takes another peer's claim, and a count that
    /// is not the number of claims given back.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn releasing_an_owners_claims_leaves_done_work_and_other_peers_alone() {
        let mut list = list_of(&["a", "b", "c", "d"]);
        list.claim("item-1", "peer-1").expect("claim");
        list.claim("item-2", "peer-1").expect("claim");
        list.complete("item-2", "peer-1").expect("complete");
        list.claim("item-3", "peer-2").expect("claim");
        assert_eq!(list.release_all("peer-1"), 1);
        assert_eq!(list.items()[0].status(), ItemStatus::Open);
        assert_eq!(list.items()[1].status(), ItemStatus::Done);
        assert_eq!(list.items()[1].owner(), Some("peer-1"));
        assert_eq!(list.items()[2].owner(), Some("peer-2"));
        assert_eq!(list.release_all("peer-1"), 0);
    }

    /// TEAMBOARD-9. A saved list comes back with its claims, and what a peer wrote is untrusted again
    /// after a restore, so a record cannot launder a peer's words into trusted ones.
    ///
    /// Rejects: a restore that loses an item or a claim, and one that labels the words trusted.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn rows_restore_items_and_claims_and_label_the_words_untrusted() {
        let mut list = list_of(&["a", "b", "c"]);
        list.claim("item-1", "peer-1").expect("claim");
        list.claim("item-2", "peer-2").expect("claim");
        list.complete("item-2", "peer-2").expect("complete");
        let restored = WorkList::restored(list.rows());
        assert_eq!(restored.rows(), list.rows());
        assert!(
            restored
                .items()
                .iter()
                .all(|item| item.label() == Label::untrusted_public())
        );
    }

    /// TEAMBOARD-9. A record can be edited, so one that fails a check restores no list: a list with
    /// fewer items sends no peer to work the record invented.
    ///
    /// Rejects: a skipped id, a blank title, an over-long description or too many items that restore
    /// a list.
    #[test]
    fn a_record_that_fails_a_check_restores_no_list() {
        let good = list_of(&["a", "b"]).rows();
        let mut skipped = good.clone();
        skipped[1].id = "item-5".into();
        assert!(WorkList::restored(skipped).items().is_empty());
        let mut untitled = good.clone();
        untitled[0].title = " ".into();
        assert!(WorkList::restored(untitled).items().is_empty());
        let mut long = good;
        long[0].description = "d".repeat(MOST_DESCRIPTION_CHARACTERS + 1);
        assert!(WorkList::restored(long).items().is_empty());
        let too_many: Vec<ItemRow> = (1..=MOST_ITEMS + 1)
            .map(|n| ItemRow {
                id: format!("item-{n}"),
                title: "t".into(),
                description: String::new(),
                status: OPEN.into(),
                owner: None,
                proposer: "p".into(),
            })
            .collect();
        assert!(WorkList::restored(too_many).items().is_empty());
    }

    /// TEAMBOARD-9. A status the driver does not write, or a claim with no owner, restores as open, so an
    /// edited record cannot give an item an owner or a state no peer holds.
    ///
    /// Rejects: an unknown status that is kept, a claim with no owner that is kept, and an owner kept
    /// on an item restored as open.
    #[test]
    fn an_odd_status_restores_open() {
        let mut odd = list_of(&["a", "b"]).rows();
        odd[0].status = "finished".into();
        odd[0].owner = Some("peer-1".into());
        odd[1].status = CLAIMED.into();
        odd[1].owner = None;
        let restored = WorkList::restored(odd);
        assert!(
            restored
                .items()
                .iter()
                .all(|item| item.status() == ItemStatus::Open && item.owner().is_none())
        );
    }

    /// TEAMBOARD-9. A claim held by a task that will not run again goes back to the list on a restore,
    /// so no item is held by a peer that cannot finish it.
    ///
    /// Rejects: a restored claim whose owner is gone, and a release that takes a live owner's claim.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn restored_claims_of_tasks_that_will_not_run_again_are_released() {
        let mut list = list_of(&["a", "b"]);
        list.claim("item-1", "peer-1").expect("claim");
        list.claim("item-2", "peer-2").expect("claim");
        let mut restored = WorkList::restored(list.rows());
        assert_eq!(restored.retain_claims(|owner| owner == "peer-2"), 1);
        assert_eq!(restored.items()[0].status(), ItemStatus::Open);
        assert_eq!(restored.items()[1].owner(), Some("peer-2"));
    }
}
