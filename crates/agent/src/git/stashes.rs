//! The entries of the stash, newest first, read from the stash's reflog.

use gix_hash::ObjectId;

use super::out::{Out, nothing_past, one_line};
use super::survey::read_if_present;
use super::{Declined, MAX_COUNT, Repository, Request};

/// One entry of `logs/refs/stash`: the commit the entry saved and the message it was saved with.
struct Entry {
    commit: ObjectId,
    message: String,
}

/// The entries of a stash reflog, oldest first as the file holds them, and how many lines were not
/// the shape of one.
///
/// A line is `<old id> <new id> <who> <when> <zone>\t<message>`. Only the new id and the message
/// are kept, and nothing is decided from the message: it is printed and not read.
fn entries(bytes: &[u8]) -> (Vec<Entry>, usize) {
    let mut found = Vec::new();
    let mut skipped = 0;
    for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
        match entry(line) {
            Some(entry) => found.push(entry),
            None => skipped += 1,
        }
    }
    (found, skipped)
}

fn entry(line: &[u8]) -> Option<Entry> {
    let tab = line.iter().position(|b| *b == b'\t')?;
    let (head, message) = (&line[..tab], &line[tab + 1..]);
    let mut words = head.splitn(3, |b| *b == b' ');
    let old = words.next()?;
    let new = words.next()?;
    words.next()?;
    for id in [old, new] {
        if id.len() != 40 || !id.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
    }
    Some(Entry {
        commit: ObjectId::from_hex(new).ok()?,
        message: one_line(message),
    })
}

impl Repository {
    /// The stash's entries newest first, as `git stash list` lists them
    /// ([GIT-18](../../../../docs/specs/tools/read-git.md#GIT-18)). `Some` with the skip that lists
    /// the rest, where entries were left for another page.
    pub(super) fn stashes(
        &self,
        out: &mut Out<'_>,
        request: &Request<'_>,
    ) -> Result<Option<usize>, Declined> {
        let path = self.git_dir.join("logs").join("refs").join("stash");
        let Some(bytes) = read_if_present(&path)? else {
            out.text.line("(no stash)");
            return Ok(None);
        };
        let (mut found, skipped) = entries(&bytes);
        found.reverse();
        let total = found.len();
        let start = request.skip.min(total);
        let end = start
            .saturating_add(request.count.min(MAX_COUNT))
            .min(total);
        for (at, entry) in found.iter().enumerate().take(end).skip(start) {
            let commit = self.log_entry(&entry.commit, false)?.remove(0);
            out.text
                .line(&format!("stash@{{{at}}} {commit} {}", entry.message));
        }
        if total == 0 {
            out.text.line("(no stash)");
        } else if start == end {
            nothing_past(out, request.skip, "stash entries");
        }
        if skipped > 0 {
            out.text.line(&format!(
                "({skipped} line{} of the stash's reflog were not an entry and are not listed)",
                if skipped == 1 { "" } else { "s" }
            ));
        }
        Ok((end < total).then_some(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reflog_line_is_read_for_its_new_id_and_its_message() {
        let line = b"0000000000000000000000000000000000000000 96365a67281588f20c2439ad0b7c058bb5dfeef2 t <t@t> 1796160193 -0800\tOn main: wip one";
        let (found, skipped) = entries(line);
        assert_eq!(skipped, 0);
        assert_eq!(
            found[0].commit.to_hex().to_string(),
            "96365a67281588f20c2439ad0b7c058bb5dfeef2"
        );
        assert_eq!(found[0].message, "On main: wip one");
    }

    #[test]
    fn a_line_of_another_shape_is_counted_and_not_kept() {
        for line in [
            &b"no tab here"[..],
            b"short 96365a67281588f20c2439ad0b7c058bb5dfeef2 t <t@t> 1 +0000\tm",
            b"0000000000000000000000000000000000000000 xyz t <t@t> 1 +0000\tm",
            b"0000000000000000000000000000000000000000 96365a67281588f20c2439ad0b7c058bb5dfeef2\tm",
        ] {
            let (found, skipped) = entries(line);
            assert!(found.is_empty(), "{}", String::from_utf8_lossy(line));
            assert_eq!(skipped, 1);
        }
    }
}
