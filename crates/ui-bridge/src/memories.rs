// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The answer to `memory.list`: each definition's memory path and what the map says of it
//! ([MEMORY-12]).
//!
//! The listing is the one the terminal's `/memory` draws, from
//! `bravebot_agent::agents::memories_with_left`. Nothing here reads a memory file.
//!
//! [MEMORY-12]: ../../../docs/specs/definition-memory.md

use bravebot_agent::memory::{Listed, Standing};
use serde_json::{Value, json};

/// `{ memories: [{ name, path, standing, recorded }], left: [name] }` for `listed` and `left`.
///
/// The path is spelled as the `permissions.list` rows spell one, with no `~` shortening.
pub fn listing(listed: &[Listed], left: &[String]) -> Value {
    json!({
        "memories": listed.iter().map(|entry| json!({
            "name": entry.name,
            "path": entry.path.to_string_lossy(),
            "standing": standing(entry.standing),
            "recorded": entry.recorded,
        })).collect::<Vec<_>>(),
        "left": left,
    })
}

/// The word the wire gives a standing.
fn standing(standing: Standing) -> &'static str {
    match standing {
        Standing::Withheld => "withheld",
        Standing::Withdrawn => "withdrawn",
        Standing::NotRead => "notRead",
        Standing::Empty => "empty",
        Standing::Kept => "kept",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MEMORY-12: each standing has its own word, the record is carried apart from the standing,
    /// and the definitions left without a memory are named.
    #[test]
    fn each_standing_is_listed_with_its_path() {
        let listed = |name: &str, standing, recorded| Listed {
            records: false,
            name: name.to_string(),
            path: format!("/work/.bravebot/memory/{name}.md").into(),
            standing,
            recorded,
        };
        let answer = listing(
            &[
                listed("a", Standing::Withheld, false),
                listed("b", Standing::Withheld, true),
                listed("c", Standing::NotRead, false),
                listed("d", Standing::Empty, false),
                listed("e", Standing::Kept, false),
                listed("g", Standing::Withdrawn, false),
            ],
            &["f".to_string()],
        );
        assert_eq!(
            answer,
            json!({
                "memories": [
                    {"name": "a", "path": "/work/.bravebot/memory/a.md", "standing": "withheld", "recorded": false},
                    {"name": "b", "path": "/work/.bravebot/memory/b.md", "standing": "withheld", "recorded": true},
                    {"name": "c", "path": "/work/.bravebot/memory/c.md", "standing": "notRead", "recorded": false},
                    {"name": "d", "path": "/work/.bravebot/memory/d.md", "standing": "empty", "recorded": false},
                    {"name": "e", "path": "/work/.bravebot/memory/e.md", "standing": "kept", "recorded": false},
                    {"name": "g", "path": "/work/.bravebot/memory/g.md", "standing": "withdrawn", "recorded": false},
                ],
                "left": ["f"],
            })
        );
    }

    #[test]
    fn nothing_listed_is_two_empty_lists() {
        assert_eq!(listing(&[], &[]), json!({"memories": [], "left": []}));
    }
}
