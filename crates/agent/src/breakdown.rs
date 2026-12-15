//! What `/context` and `/cost` report, worked out once for every client (SHARE-001): the terminal
//! and the desktop bridge each word the result and decide nothing of their own.

use crate::request_view::{RequestView, Section};
use std::collections::BTreeMap;

/// What `/context` says about the session's context, in its order of cases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextReading {
    /// No request has been measured against a known budget.
    NotMeasured,
    /// Compaction shortened the conversation and no request has been measured since.
    Compacted,
    /// The last request came to `used` tokens against `budget`, and no request built in this
    /// process is there to divide it by.
    NoRequest { used: u64, budget: u64 },
    /// The last request came to `used` tokens against `budget`, split into
    /// [`RequestView::sections`].
    Measured {
        used: u64,
        budget: u64,
        sections: Vec<(Section, u64)>,
    },
}

impl ContextReading {
    /// The reading for a session whose last count was `measured`, as `(used, budget)` with the
    /// budget the caller knows for it, or `None` when nothing has been measured; `compacted` when
    /// compaction shortened the conversation and nothing was measured since; and `last_request`
    /// the last request the session's own turn built.
    ///
    /// A count against a budget of zero is not measured: with no budget known, the reading has
    /// nothing to be measured against.
    pub fn of(
        measured: Option<(u64, u64)>,
        compacted: bool,
        last_request: Option<&RequestView>,
    ) -> Self {
        let (used, budget) = match measured {
            Some((used, budget)) if budget > 0 => (used, budget),
            _ if compacted => return Self::Compacted,
            _ => return Self::NotMeasured,
        };
        match last_request {
            None => Self::NoRequest { used, budget },
            Some(view) => Self::Measured {
                used,
                budget,
                sections: view.sections(used),
            },
        }
    }
}

/// What `/cost` says the session has spent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spend {
    /// The session total, with what the running turn has spent so far in it.
    pub total: u64,
    /// What each turn was charged, by turn number, the running turn's tokens in its row. Turn zero
    /// is what was spent before the first turn.
    pub rows: BTreeMap<usize, u64>,
    /// What the total holds that no row accounts for, such as what a session resumed from a record
    /// written before turns were charged separately spent before the resume.
    pub unattributed: u64,
}

impl Spend {
    /// The breakdown for a session whose ended turns were charged `charged` in all and `spend` by
    /// turn, whose turn number `turns` counts the one running, and whose running turn has spent
    /// `running` so far. A turn still running is charged when it ends, so asked mid-turn (CMD-8)
    /// what it has spent is added to its own row and to the total here.
    pub fn of(charged: u64, spend: &BTreeMap<usize, u64>, turns: usize, running: u64) -> Self {
        let mut rows = spend.clone();
        if running > 0 {
            let row = rows.entry(turns).or_default();
            *row = row.saturating_add(running);
        }
        let total = charged.saturating_add(running);
        let attributed = rows
            .values()
            .fold(0u64, |sum, row| sum.saturating_add(*row));
        let unattributed = total.saturating_sub(attributed);
        Self {
            total,
            rows,
            unattributed,
        }
    }
}

/// What the tokens of the turns that have ended were spent on, as `/cost` lists them after the turn
/// rows ([SESSION-43](../../../docs/specs/sessions.md#SESSION-43)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PurposeRows {
    /// The purposes that hold tokens, in the order of [`crate::outcome::Purpose::ALL`].
    pub rows: Vec<(crate::outcome::Purpose, u64)>,
    /// What the total holds that no purpose accounts for. A session resumed from a record written
    /// before purposes were kept holds all of its earlier tokens here.
    pub unsplit: u64,
}

impl PurposeRows {
    /// The rows for a session whose ended turns were charged `charged` tokens in all, of which
    /// `purposes` says what they were for. The rows and `unsplit` add up to `charged`, except
    /// where the purposes hold more than was charged, which a record edited by hand can do and
    /// which leaves `unsplit` at zero.
    pub fn of(charged: u64, purposes: &crate::outcome::Purposes) -> Self {
        Self {
            rows: purposes
                .held()
                .filter(|(_, tokens)| *tokens > 0)
                .collect::<Vec<_>>(),
            unsplit: charged.saturating_sub(purposes.total()),
        }
    }

    /// Whether the session recorded no purpose at all, so that nothing here is a split: a session
    /// that has spent nothing, or one whose record was written before purposes were kept.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// `part` as a whole percentage of `whole`, rounded down, and zero of a zero whole: the share a
/// `/cost` or `/context` row is shown with.
pub fn share(part: u64, whole: u64) -> u64 {
    match whole {
        0 => 0,
        whole => part.saturating_mul(100) / whole,
    }
}

/// What the requests sent to one service for one model cost in all, as `/cost` lists it
/// ([SESSION-42](../../../docs/specs/sessions.md#SESSION-42)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServedRow {
    /// The id of the service the requests were sent to.
    pub provider: String,
    /// The model name they were sent for.
    pub model: String,
    /// How many requests.
    pub requests: u64,
    /// What they cost in all.
    pub tokens: u64,
    /// Of those, what they sent.
    pub input_tokens: u64,
    /// Of those, what the model wrote.
    pub output_tokens: u64,
}

/// The attributed requests grouped by service and model, in the order each pair was first used.
///
/// Sums saturate, as every token sum does. The rows add up to what the entries hold, which is
/// the part of the session total the planner's own requests account for, and the total itself is
/// not taken from here.
pub fn served_rows(served: &[crate::outcome::Served]) -> Vec<ServedRow> {
    let mut rows: Vec<ServedRow> = Vec::new();
    for entry in served {
        let at = rows
            .iter()
            .position(|row| row.provider == entry.provider && row.model == entry.model);
        let at = at.unwrap_or_else(|| {
            rows.push(ServedRow {
                provider: entry.provider.clone(),
                model: entry.model.clone(),
                ..ServedRow::default()
            });
            rows.len() - 1
        });
        let row = &mut rows[at];
        row.requests = row.requests.saturating_add(1);
        row.tokens = row.tokens.saturating_add(entry.tokens);
        row.input_tokens = row.input_tokens.saturating_add(entry.input_tokens);
        row.output_tokens = row.output_tokens.saturating_add(entry.output_tokens);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn served(provider: &str, model: &str, tokens: u64) -> crate::outcome::Served {
        crate::outcome::Served {
            turn: 1,
            provider: provider.to_string(),
            model: model.to_string(),
            tokens,
            input_tokens: tokens - 1,
            output_tokens: 1,
        }
    }

    /// SESSION-42: `/cost` and the desktop panel group the entries by the pair of service and
    /// model, in the order each pair was first used, and the rows add up to the entries.
    ///
    /// The faults it rejects: grouping by model alone (the same model on two services merges), by
    /// provider alone, or sorting the rows, and a sum that drops an entry.
    #[test]
    fn the_requests_are_grouped_by_service_and_model_in_first_use_order() {
        let rows = served_rows(&[
            served("gateway", "m", 10),
            served("aichat", "m", 20),
            served("gateway", "m", 30),
            served("gateway", "other", 40),
        ]);
        let seen: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    row.provider.as_str(),
                    row.model.as_str(),
                    row.requests,
                    row.tokens,
                )
            })
            .collect();
        assert_eq!(
            seen,
            vec![
                ("gateway", "m", 2, 40),
                ("aichat", "m", 1, 20),
                ("gateway", "other", 1, 40),
            ]
        );
        assert_eq!(rows[0].input_tokens, 38);
        assert_eq!(rows[0].output_tokens, 2);
        assert!(served_rows(&[]).is_empty());
    }

    /// A sum past `u64::MAX` stops at it, as every token sum does, and does not panic.
    #[test]
    fn a_row_total_saturates() {
        let rows = served_rows(&[served("a", "m", u64::MAX), served("a", "m", 5)]);
        assert_eq!(rows[0].tokens, u64::MAX);
    }

    fn view() -> RequestView {
        RequestView {
            model: String::new(),
            spans: Vec::new(),
            tools: vec!["read".to_owned()],
            tools_bytes: 10,
        }
    }

    #[test]
    fn a_count_against_no_known_budget_is_not_measured_unless_compacted() {
        assert_eq!(
            ContextReading::of(Some((500, 0)), false, Some(&view())),
            ContextReading::NotMeasured
        );
        assert_eq!(
            ContextReading::of(None, false, Some(&view())),
            ContextReading::NotMeasured
        );
        assert_eq!(
            ContextReading::of(Some((500, 0)), true, Some(&view())),
            ContextReading::Compacted
        );
    }

    #[test]
    fn a_compacted_conversation_says_so_before_the_request_is_asked_for() {
        assert_eq!(
            ContextReading::of(None, true, None),
            ContextReading::Compacted
        );
    }

    #[test]
    fn a_count_with_no_request_to_divide_it_by_says_that() {
        assert_eq!(
            ContextReading::of(Some((500, 1000)), false, None),
            ContextReading::NoRequest {
                used: 500,
                budget: 1000
            }
        );
    }

    #[test]
    fn a_measured_count_is_split_into_the_requests_sections() {
        let view = view();
        assert_eq!(
            ContextReading::of(Some((500, 1000)), true, Some(&view)),
            ContextReading::Measured {
                used: 500,
                budget: 1000,
                sections: view.sections(500),
            }
        );
    }

    #[test]
    fn the_running_turn_is_added_to_its_own_row_and_to_the_total() {
        let spend = BTreeMap::from([(1, 100), (2, 50)]);
        assert_eq!(
            Spend::of(150, &spend, 3, 25),
            Spend {
                total: 175,
                rows: BTreeMap::from([(1, 100), (2, 50), (3, 25)]),
                unattributed: 0,
            }
        );
    }

    #[test]
    fn figures_at_the_largest_number_saturate_in_the_total_and_the_running_row() {
        let spend = BTreeMap::from([(1, u64::MAX), (2, u64::MAX)]);
        let breakdown = Spend::of(u64::MAX, &spend, 2, 25);
        assert_eq!(breakdown.total, u64::MAX);
        assert_eq!(
            breakdown.rows,
            BTreeMap::from([(1, u64::MAX), (2, u64::MAX)])
        );
        assert_eq!(breakdown.unattributed, 0);
    }

    #[test]
    fn what_no_row_accounts_for_is_unattributed() {
        let spend = BTreeMap::from([(2, 40)]);
        let breakdown = Spend::of(100, &spend, 2, 0);
        assert_eq!(breakdown.total, 100);
        assert_eq!(breakdown.rows, spend);
        assert_eq!(breakdown.unattributed, 60);
    }

    #[test]
    fn a_share_rounds_down_and_is_zero_of_nothing() {
        assert_eq!(share(1, 3), 33);
        assert_eq!(share(5, 0), 0);
    }

    /// SESSION-43: `/cost` lists the purposes that hold tokens in the fixed order, and what the
    /// total holds that no purpose accounts for is its own figure.
    ///
    /// The faults it rejects: rows in the order they were charged, a zero row listed, and a
    /// session with no split reading as one that has a purpose for everything.
    #[test]
    fn the_purposes_are_listed_in_order_and_what_they_leave_is_unsplit() {
        use crate::outcome::{Purpose, Purposes};
        let mut purposes = Purposes::default();
        purposes.add(Purpose::Side, 30);
        purposes.add(Purpose::Planner, 60);
        purposes.add(Purpose::Goal, 0);
        let rows = PurposeRows::of(100, &purposes);
        assert_eq!(rows.rows, vec![(Purpose::Planner, 60), (Purpose::Side, 30)]);
        assert_eq!(rows.unsplit, 10);
        assert!(!rows.is_empty());

        let older = PurposeRows::of(500, &Purposes::default());
        assert!(older.is_empty());
        assert_eq!(older.unsplit, 500);

        let edited = PurposeRows::of(10, &purposes);
        assert_eq!(
            edited.unsplit, 0,
            "a record edited by hand wrapped past zero"
        );
    }
}
