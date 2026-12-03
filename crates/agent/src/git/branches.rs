//! Branches, local then remote-tracking, and the commit one revision names.

use gix_hash::ObjectId;
use gix_object::Kind;

use super::out::{Out, kind_word, nothing_past};
use super::revision::{Spec, spec};
use super::{Declined, MAX_COUNT, Query, Repository, Request, SHORT, plausible_ref};

/// What `HEAD` stands on, read through its symbolic refs without resolving them to a commit.
enum Head {
    /// `HEAD` names this branch, which may have no commits yet.
    Branch(String),
    /// `HEAD` names a commit directly.
    Detached(ObjectId),
}

impl Repository {
    /// What `HEAD` names: a branch by its full name, or a commit.
    fn head_target(&self) -> Result<Head, Declined> {
        let found = self
            .refs
            .try_find("HEAD")
            .map_err(|_| Declined::Unreadable)?
            .ok_or(Declined::Unreadable)?;
        match found.target {
            gix_ref::Target::Object(id) => Ok(Head::Detached(id)),
            gix_ref::Target::Symbolic(name) => {
                let name: &[u8] = name.as_bstr();
                let name = std::str::from_utf8(name).map_err(|_| Declined::Unreadable)?;
                if !plausible_ref(name) {
                    return Err(Declined::Unreadable);
                }
                Ok(Head::Branch(name.to_owned()))
            }
        }
    }

    /// The local branches under `refs/heads` and then the remote-tracking ones under
    /// `refs/remotes`, as `git branch -a -v` lists them, with the one `HEAD` names marked
    /// ([GIT-16](../../../../docs/specs/tools/read-git.md#GIT-16)). `Some` with the skip that
    /// lists the rest, where branches were left for another page.
    pub(super) fn branches(
        &self,
        out: &mut Out<'_>,
        request: &Request<'_>,
    ) -> Result<Option<usize>, Declined> {
        let head = self.head_target()?;
        let mut lines = Vec::new();
        match &head {
            Head::Detached(id) => lines.push(format!(
                "* (HEAD detached at {}) {}",
                id.to_hex_with_len(SHORT),
                self.commit_line(*id)?
            )),
            // An unborn branch is no ref the store finds, so it is listed from `HEAD` alone.
            Head::Branch(name) if self.follow(name)?.is_none() => {
                let short = name.strip_prefix("refs/heads/").unwrap_or(name);
                lines.push(format!("* {short}"));
            }
            Head::Branch(_) => {}
        }
        for name in self.ref_names("refs/heads/", out.deadline)? {
            let current = matches!(&head, Head::Branch(on) if *on == name);
            let short = name.strip_prefix("refs/heads/").unwrap_or(&name);
            let Some(line) = self.branch_line(&name, short)? else {
                continue;
            };
            lines.push(format!("{}{line}", if current { "* " } else { "  " }));
        }
        for name in self.ref_names("refs/remotes/", out.deadline)? {
            let short = name.strip_prefix("refs/").unwrap_or(&name);
            if let Some(line) = self.branch_line(&name, short)? {
                lines.push(format!("  {line}"));
            }
        }
        let total = lines.len();
        let start = request.skip.min(total);
        let end = start
            .saturating_add(request.count.min(MAX_COUNT))
            .min(total);
        for line in &lines[start..end] {
            out.text.line(line);
        }
        if start == end {
            nothing_past(out, request.skip, "branches");
        }
        Ok((end < total).then_some(end))
    }

    /// One branch's line after its mark: its short name and its commit, or where it is symbolic
    /// the branch it stands for. `None` for a ref that names nothing a branch can.
    fn branch_line(&self, name: &str, short: &str) -> Result<Option<String>, Declined> {
        let found = self.refs.try_find(name).map_err(|_| Declined::Unreadable)?;
        let Some(reference) = found else {
            return Ok(None);
        };
        match reference.target {
            gix_ref::Target::Object(id) => {
                let (commit, kind, _) = self.peel(id, None, name)?;
                Ok((kind == Kind::Commit)
                    .then(|| self.commit_line(commit))
                    .transpose()?
                    .map(|commit| format!("{short} {commit}")))
            }
            gix_ref::Target::Symbolic(target) => {
                let target: &[u8] = target.as_bstr();
                let Ok(target) = std::str::from_utf8(target) else {
                    return Ok(None);
                };
                if !plausible_ref(target) {
                    return Ok(None);
                }
                let target = target.strip_prefix("refs/remotes/").unwrap_or(target);
                Ok(Some(format!("{short} -> {target}")))
            }
        }
    }

    /// A commit as a log prints it, on one line.
    fn commit_line(&self, id: ObjectId) -> Result<String, Declined> {
        Ok(self.log_entry(&id, false)?.remove(0))
    }

    /// The object one revision resolves to, its kind, and for a commit the commit as a log prints
    /// it; given `HEAD`, what `HEAD` stands on first
    /// ([GIT-17](../../../../docs/specs/tools/read-git.md#GIT-17)).
    pub(super) fn resolve_one(
        &self,
        out: &mut Out<'_>,
        request: &Request<'_>,
    ) -> Result<(), Declined> {
        let text = request.revision.ok_or(Declined::ResolveNeedsRevision)?;
        let one = match spec(text)? {
            Spec::One(one) => one,
            Spec::Range(..) | Spec::Symmetric(..) => {
                return Err(Declined::TakesOne(Query::Resolve, text.trim().to_owned()));
            }
            Spec::Pair(..) => return Err(Declined::PairIsForDiff(text.trim().to_owned())),
        };
        if one.contains(':') {
            return Err(Declined::ResolveTakesNoPath);
        }
        if matches!(one, "HEAD" | "@") {
            out.text.line(&match self.head_target()? {
                Head::Branch(name) => format!(
                    "HEAD is on {}",
                    name.strip_prefix("refs/heads/").unwrap_or(&name)
                ),
                Head::Detached(_) => "HEAD is detached".to_owned(),
            });
        }
        let resolved = self.resolve(one, out.deadline, out.withheld)?;
        let (kind, _) = self
            .objects
            .header(&resolved.id)?
            .ok_or(Declined::Unreadable)?;
        out.text
            .line(&format!("{} {}", resolved.id.to_hex(), kind_word(kind)));
        if let Ok((commit, Kind::Commit, _)) = self.peel(resolved.id, Some(Kind::Commit), one) {
            out.text.line(&self.commit_line(commit)?);
        }
        Ok(())
    }
}
