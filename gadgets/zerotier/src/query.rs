// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Query intent dispatch and fuzzy matching.
//!
//! The launcher invokes `query()` per keystroke. This module
//! covers two concerns:
//!
//! * **Intent detection.** `intent_for` classifies the query
//!   into `Match` (fuzzy match against known networks) or
//!   `JoinById` (the input is exactly 16 hex characters and
//!   maps to either an existing entry or a synthetic
//!   `"Connect to network <id>"` entry).
//!
//! * **Match scoring.** `match_networks` ranks network names
//!   with the launcher's matcher (`ui::rank`) and assembles
//!   scored matches with state-tier-aware base scores so
//!   connected networks rank above stored-only candidates.
//!
//! Score-tier rationale (referenced from `ranges:` comments
//! around the codebase): bangs sit at a fixed 1000, the
//! built-in URL gadget at 500. Connected ZeroTier entries
//! slot between (750), joined-offline near URL (450),
//! known-only below (250), synthetic Intent B at the floor
//! (125). Frecency adds up to ~3000 on top, so frequently
//! used entries rise to the top regardless of base tier.

use crate::api::{Network, NetworkStatus};

/// 16 hex characters, case-insensitive, no separators.
fn is_zt_network_id(s: &str) -> bool {
    s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Debug, PartialEq, Eq)]
pub enum Intent {
    /// Empty query — produce no entries.
    None,
    /// Bare 16-hex-char input. Matched against history first;
    /// if absent, the entry-builder produces a synthetic
    /// `"Join ZeroTier Network: <id>"` entry.
    JoinById(String),
    /// Fuzzy-match against known networks by name. Partial-id
    /// matching is intentionally not supported — short queries
    /// would otherwise hit every 16-char hex id and pollute
    /// the result list. Full-id queries take the `JoinById`
    /// path and find the row by exact match instead.
    Match(String),
}

pub fn intent_for(query: &str) -> Intent {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Intent::None;
    }
    if is_zt_network_id(trimmed) {
        return Intent::JoinById(trimmed.to_ascii_lowercase());
    }
    Intent::Match(trimmed.to_string())
}

/// Unified per-network row used by the launcher path. Built
/// from the join of live `GET /network` results and the
/// `networks` history table.
#[derive(Debug, Clone)]
pub struct NetworkRow {
    pub id: String,
    pub name: String,
    pub state: NetworkState,
    pub assigned_addresses: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkState {
    /// Live with `status == OK` — traffic flowing.
    Connected,
    /// Live with any other status. Carries the status so the
    /// launcher can pick a precise badge.
    JoinedOffline(NetworkStatus),
    /// In history only; not currently joined per the daemon.
    KnownOnly,
}

impl NetworkRow {
    pub fn from_live(net: &Network) -> Self {
        let state = match net.status {
            NetworkStatus::Ok => NetworkState::Connected,
            other => NetworkState::JoinedOffline(other),
        };
        Self {
            id: net.id.clone(),
            name: net.name.clone(),
            state,
            assigned_addresses: net.assigned_addresses.clone(),
        }
    }
}

/// Base score per state tier. Combined additively with the
/// per-match matcher score.
pub fn base_score_for(state: NetworkState) -> u32 {
    match state {
        NetworkState::Connected => 750,
        NetworkState::JoinedOffline(_) => 450,
        NetworkState::KnownOnly => 250,
    }
}

/// Keyword that addresses the gadget by name. Any prefix of at
/// least [`MIN_KEYWORD_LEN`] characters counts, so `zer`,
/// `zero` and `zerotier` all do.
const KEYWORD: &str = "zerotier";

/// Shortest keyword prefix that still addresses the gadget.
/// Shorter prefixes match too many unrelated queries in a
/// global keystroke search.
const MIN_KEYWORD_LEN: usize = 3;

/// Whether the query is about ZeroTier, independent of the
/// daemon's state. Failure entries (missing token, rejected
/// token, daemon down) appear only for such queries, so they
/// don't show up under every unrelated search.
///
/// A query is about ZeroTier when it is a full network id,
/// when its first word is a keyword prefix, or when it
/// matches the name of a remembered network. `known` comes
/// from the local history table, which stays readable while
/// the daemon is down.
pub fn addresses_zerotier(intent: &Intent, known: &[NetworkRow]) -> bool {
    match intent {
        Intent::None => false,
        Intent::JoinById(_) => true,
        Intent::Match(q) => {
            let first = q
                .split_whitespace()
                .next()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            let is_keyword = first.len() >= MIN_KEYWORD_LEN && KEYWORD.starts_with(&first);
            is_keyword || !match_networks(q, known).is_empty()
        }
    }
}

/// Synthetic Intent B base score — slot below every state
/// tier so a real-network match for an exact-id input
/// outranks the synthetic.
pub const SYNTHETIC_CONNECT_SCORE: u32 = 125;

/// Stable entry id format: `network:<lowercase-id>`. Used by
/// the host's frecency layer to recognize repeated
/// selections of the same network across queries.
pub fn entry_id(network_id: &str) -> String {
    format!("network:{}", network_id.to_ascii_lowercase())
}

/// Match a query against the supplied rows and return one
/// scored entry per match. Rows whose name doesn't match drop
/// out; matches keep their network state in the score so
/// callers can sort by total without re-grouping.
///
/// Matching is name-only. Partial-id queries do not match here
/// — full-id queries take the `JoinById` intent path and find
/// the row by exact match. Allowing partial-id fuzzy matching
/// pollutes the result list because the matcher's smart matching is
/// permissive against 16-char hex ids and short queries hit
/// nearly every row.
///
/// Ranks with the model crate's `ui::rank`, the matcher and
/// configuration of the host's catalog, so gadget and host
/// scoring behave identically and the highlights count UTF-16
/// units of the name the launcher shows.
pub fn match_networks(query: &str, rows: &[NetworkRow]) -> Vec<ScoredMatch> {
    use torchsnap_gadget_sdk::prelude::{Never, ui};

    // Each row is ranked by its name alone, under its index as the
    // key, so the matches find their rows again.
    let names = rows
        .iter()
        .enumerate()
        .map(|(index, row)| ui::item::<Never>(index.to_string(), row.name.as_str()));
    let mut out: Vec<ScoredMatch> = ui::rank(query, names)
        .into_iter()
        .map(|ranked| {
            let index: usize = ranked.item.key().parse().expect("keyed by the row index");
            let row = &rows[index];
            ScoredMatch {
                row: row.clone(),
                score: base_score_for(row.state).saturating_add(ranked.score),
                title_highlight_positions: ranked.item.title_highlight_offsets().to_vec(),
            }
        })
        .collect();

    // Sort descending by total score so the launcher can
    // stable-sort across gadgets later without re-ordering
    // the within-gadget order.
    out.sort_by_key(|r| std::cmp::Reverse(r.score));
    out
}

/// One result of [`match_networks`]. Carries the matched row,
/// the combined score, and the highlight positions on the
/// (name) title.
#[derive(Debug, Clone)]
pub struct ScoredMatch {
    pub row: NetworkRow,
    pub score: u32,
    pub title_highlight_positions: Vec<u32>,
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
