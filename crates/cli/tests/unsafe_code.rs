//! What every crate root in this workspace says about `unsafe`.
//!
//! [LAYER-4] is the clause. The attribute at a root is what makes "this crate contains no unsafe"
//! the compiler's decision, and a crate that was never given one compiles exactly as well as a
//! crate that was, so nothing about adding the next crate surfaces the omission. This is what
//! surfaces it.
//!
//! The property belongs to the workspace rather than to any one crate, and it lives here because
//! this is the crate the shipped binary is built from.
//!
//! [LAYER-4]: ../../../docs/specs/layering.md

use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

/// The crate roots Cargo finds in a member without being told, relative to its directory.
const DISCOVERED_ROOTS: [&str; 3] = ["src/lib.rs", "src/main.rs", "build.rs"];

/// The directories beside a member whose `.rs` files Cargo compiles as crates of their own,
/// without the manifest naming any of them.
///
/// `tests` is absent for the same reason `[[test]]` is below: what a file there compiles to is
/// its own crate that no root attribute reaches, which is the known cost recorded beside the
/// clause.
const DISCOVERED_TARGET_DIRECTORIES: [&str; 3] = ["src/bin", "examples", "benches"];

/// The manifest sections whose `path` names a crate root as well.
///
/// `[[test]]` is absent deliberately. A file under `tests/` is its own crate that no root
/// attribute reaches, which is the known cost recorded beside the clause.
const TARGET_SECTIONS: [&str; 4] = ["[lib]", "[[bin]]", "[[example]]", "[[bench]]"];

/// What a crate root says about unsafe code.
#[derive(Debug, PartialEq)]
enum Declaration {
    /// `#![forbid(unsafe_code)]`: no `unsafe` in the crate, and nothing inside it can reopen that.
    Forbidden,
    /// `#![deny(unsafe_code)]`: an error except where a site allows it by name.
    Denied,
    /// Nothing at the root, so the compiler decides nothing.
    Absent,
}

/// Read the declaration off a crate root.
///
/// Only the crate's own prologue counts. An inner attribute may appear only before any item, so
/// the first line that is neither one nor a comment ends it: reading further would take an
/// attribute written inside a nested module for a statement about the crate.
///
/// `#![forbid(unsafe_code)]` is the crate's policy, whereas the same attribute without the `!` is
/// one item's, and an `allow` at the root is the shape of skipping the rule rather than obeying it.
fn declaration(source: &str) -> Declaration {
    for line in source.lines() {
        let line = line.split("//").next().unwrap_or(line).trim();
        if line.is_empty() {
            continue;
        }
        let Some(rest) = line.strip_prefix("#![") else {
            return Declaration::Absent;
        };
        // Still in the prologue, just not a lint attribute: `#![no_std]` and the like.
        let Some(rest) = rest.strip_suffix(")]") else {
            continue;
        };
        let Some((lint, lints)) = rest.split_once('(') else {
            continue;
        };
        if !lints.split(',').any(|name| name.trim() == "unsafe_code") {
            continue;
        }
        match lint {
            "forbid" => return Declaration::Forbidden,
            "deny" => return Declaration::Denied,
            _ => continue,
        }
    }
    Declaration::Absent
}

/// The workspace members, read from the root manifest rather than found by walking `crates/`: a
/// directory that is not a member is not compiled, and a member outside `crates/` would be missed
/// by a walk while still shipping in the binary.
fn members(manifest: &str) -> Vec<String> {
    let mut workspace_table = false;
    let mut assignment = String::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            workspace_table = line == "[workspace]";
            continue;
        }
        if !workspace_table || (assignment.is_empty() && !line.starts_with("members")) {
            continue;
        }
        assignment.push_str(line);
        if line.contains(']') {
            break;
        }
    }
    assignment
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// The crate roots a member's own manifest names, so a target at a path Cargo would not have found
/// is checked rather than skipped.
fn declared_roots(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut paths = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        if !TARGET_SECTIONS.contains(&section.as_str()) {
            continue;
        }
        if let Some(value) = line.strip_prefix("path")
            && let Some(path) = value.split('"').nth(1)
        {
            paths.push(path.to_string());
        }
    }
    paths
}

/// Every file in one of a member's auto-discovered target directories, which Cargo compiles as a
/// crate of its own with nothing in the manifest saying so.
fn discovered_targets(directory: &Path, subdirectory: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(directory.join(subdirectory)) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .map(|path| {
            let name = path.file_name().expect("a file name").to_string_lossy();
            format!("{subdirectory}/{name}")
        })
        .collect()
}

/// The root of the workspace this test is compiled in.
fn workspace() -> PathBuf {
    // CARGO_MANIFEST_DIR is `<workspace>/crates/cli`, so two pops reach the root.
    let mut workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    workspace.pop();
    workspace.pop();
    workspace
}

/// Every crate root in the workspace, as a workspace-relative name and the file to read.
fn crate_roots() -> Vec<(String, PathBuf)> {
    let workspace = workspace();

    let manifest =
        std::fs::read_to_string(workspace.join("Cargo.toml")).expect("the workspace manifest");
    let members = members(&manifest);
    assert!(
        !members.is_empty(),
        "no workspace members were read out of Cargo.toml, so this test would pass by checking \
         nothing. The `members` list is what it reads; follow it if it has moved"
    );

    let mut roots = Vec::new();
    for member in members {
        let directory = workspace.join(&member);
        let member_manifest = std::fs::read_to_string(directory.join("Cargo.toml"))
            .expect("a workspace member's manifest");

        let mut relative: BTreeSet<String> =
            DISCOVERED_ROOTS.iter().map(|&root| root.into()).collect();
        relative.extend(declared_roots(&member_manifest));
        for subdirectory in DISCOVERED_TARGET_DIRECTORIES {
            relative.extend(discovered_targets(&directory, subdirectory));
        }

        let found: Vec<(String, PathBuf)> = relative
            .iter()
            .map(|root| (format!("{member}/{root}"), directory.join(root)))
            .filter(|(_, path)| path.exists())
            .collect();
        assert!(
            !found.is_empty(),
            "{member} has no crate root among {relative:?}, so this test says nothing about it. \
             Its root is somewhere else; name that path in the manifest or in DISCOVERED_ROOTS"
        );
        roots.extend(found);
    }
    roots
}

/// Whether unsafe code is allowed at a named site anywhere under a path.
fn names_an_exemption(path: &Path) -> bool {
    if path.is_dir() {
        return std::fs::read_dir(path)
            .expect("a source directory")
            .any(|entry| names_an_exemption(&entry.expect("a directory entry").path()));
    }
    if path.extension().is_none_or(|extension| extension != "rs") {
        return false;
    }
    allows_unsafe_code(&std::fs::read_to_string(path).expect("a source file"))
}

/// Whether `source` has an `#[allow(...)]` that names `unsafe_code`. rustfmt wraps an attribute
/// whose reason is long over several lines, and the line holding `)]` ends it.
fn allows_unsafe_code(source: &str) -> bool {
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if !line.trim().starts_with("#[allow(") {
            continue;
        }
        let mut attribute = line.trim().to_string();
        while !attribute.contains(")]") {
            let Some(next) = lines.next() else { break };
            attribute.push_str(next.trim());
        }
        if attribute.contains("unsafe_code") {
            return true;
        }
    }
    false
}

/// The rule itself: nothing compiles here without having answered the question.
#[test]
fn every_crate_root_says_what_it_does_about_unsafe() {
    for (name, path) in crate_roots() {
        let source = std::fs::read_to_string(&path).expect("a crate root");
        assert!(
            declaration(&source) != Declaration::Absent,
            "{name} declares nothing about unsafe code in its own prologue. Add \
             `#![forbid(unsafe_code)]`, or `#![deny(unsafe_code)]` with an \
             `#[allow(unsafe_code)]` at each site that needs one"
        );
    }
}

/// An example and a benchmark are crate roots the same way a file under `src/bin` is: Cargo finds
/// them without being told, and `cargo clippy --all-targets` compiles them. Only `tests/` is
/// excused, so a set of roots that stops at `src/bin` leaves targets the workspace builds with
/// nothing said about what they do with unsafe, which is the omission the rule above exists to
/// catch and would silently not catch for them.
#[test]
fn the_rule_reaches_every_example_and_benchmark_beside_a_crate() {
    let workspace = workspace();
    let manifest =
        std::fs::read_to_string(workspace.join("Cargo.toml")).expect("the workspace manifest");
    let roots: BTreeSet<String> = crate_roots().into_iter().map(|(name, _)| name).collect();

    let mut reached = 0;
    for member in members(&manifest) {
        for subdirectory in ["examples", "benches"] {
            let Ok(entries) = std::fs::read_dir(workspace.join(&member).join(subdirectory)) else {
                continue;
            };
            for entry in entries {
                let path = entry.expect("a directory entry").path();
                if path.extension().is_none_or(|extension| extension != "rs") {
                    continue;
                }
                let name = path.file_name().expect("a file name").to_string_lossy();
                let root = format!("{member}/{subdirectory}/{name}");
                assert!(
                    roots.contains(&root),
                    "{root} is a crate root Cargo compiles and crate_roots() never reads, so the \
                     rule says nothing about it. DISCOVERED_TARGET_DIRECTORIES is the list it \
                     walks"
                );
                reached += 1;
            }
        }
    }
    assert!(
        reached > 0,
        "the workspace has no example and no benchmark, so this test checked nothing. If the last \
         one is gone for good, this test goes with it rather than passing on an empty set"
    );
}

/// `deny` is the weaker of the two, because an `allow` further down reopens what it closed. A
/// crate with nothing to exempt has no reason to accept that, so taking `deny` where `forbid`
/// would do is how the rule gets obeyed in letter and lost in substance.
#[test]
fn a_crate_that_exempts_nothing_forbids_rather_than_denies() {
    for (name, path) in crate_roots() {
        let source = std::fs::read_to_string(&path).expect("a crate root");
        if declaration(&source) != Declaration::Denied {
            continue;
        }
        // What the attribute reaches: the directory a `src/` root sits in, and nothing but itself
        // for a build script, which is one file.
        let reach = if path.ends_with("build.rs") {
            path.clone()
        } else {
            path.parent()
                .expect("a crate root has a parent")
                .to_path_buf()
        };
        assert!(
            names_an_exemption(&reach),
            "{name} denies unsafe code and exempts nothing, so it can say `forbid` instead and \
             close the crate to an `allow` added later"
        );
    }
}

/// `bravebot-sandbox` denies `clippy::undocumented_unsafe_blocks` at its library root and at each
/// root under `tests/`, so a block there without a `// SAFETY:` comment is an error. The library
/// root reaches `src/`, and each file under `tests/` is a root of its own.
#[test]
fn every_sandbox_root_that_has_unsafe_denies_undocumented_blocks() {
    const ATTRIBUTE: &str = "#![deny(clippy::undocumented_unsafe_blocks)]";

    fn has_unsafe(path: &Path) -> bool {
        if path.is_dir() {
            return std::fs::read_dir(path)
                .expect("a source directory")
                .any(|entry| has_unsafe(&entry.expect("a directory entry").path()));
        }
        path.extension().is_some_and(|extension| extension == "rs")
            && std::fs::read_to_string(path)
                .expect("a source file")
                .lines()
                .any(|line| {
                    let line = line.trim_start();
                    !line.starts_with("//")
                        && (line.contains("unsafe {")
                            || line.contains("unsafe impl")
                            || line.contains("unsafe fn")
                            || line.contains("unsafe extern"))
                })
    }

    let sandbox = workspace().join("crates/sandbox");
    let mut roots = vec![(sandbox.join("src/lib.rs"), sandbox.join("src"))];
    for entry in std::fs::read_dir(sandbox.join("tests")).expect("the sandbox tests directory") {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            roots.push((path.clone(), path));
        }
    }

    let mut with_unsafe = 0;
    for (root, reach) in roots {
        if !has_unsafe(&reach) {
            continue;
        }
        with_unsafe += 1;
        let source = std::fs::read_to_string(&root).expect("a crate root");
        assert!(
            source.lines().any(|line| line.trim() == ATTRIBUTE),
            "{} has `unsafe` and does not carry `{ATTRIBUTE}`",
            root.display()
        );
    }
    assert!(
        with_unsafe > 0,
        "no sandbox root has `unsafe`, so this test checked nothing"
    );
}

/// What an `unsafe` keyword introduces.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Site {
    /// `unsafe { .. }`.
    Block,
    /// `unsafe impl` and `unsafe trait`.
    Impl,
    /// `unsafe extern "C" { .. }`, the declarations of foreign functions.
    ExternBlock,
    /// `unsafe fn` and `unsafe extern "C" fn`, with a name: a definition, whose caller contract is
    /// a `# Safety` section of its docs. A function pointer type has no name and is not a site.
    Function,
}

/// Whether `rest`, the text after `fn`, names a function rather than opening a pointer type.
fn names_a_function(rest: &str) -> bool {
    !rest.trim_start().starts_with('(')
}

/// The sites on one line of source. A comment on the line is not read, and a word that only
/// begins with `unsafe`, such as the lint name `unsafe_code`, is not the keyword.
#[expect(
    clippy::string_slice,
    reason = "the offsets are those of the ASCII keyword `unsafe` in the same string"
)]
fn unsafe_sites(line: &str) -> Vec<Site> {
    let code = line.split("//").next().unwrap_or(line);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut sites = Vec::new();
    for (at, _) in code.match_indices("unsafe") {
        let after = &code[at + "unsafe".len()..];
        if code[..at].chars().next_back().is_some_and(is_word)
            || after.chars().next().is_some_and(is_word)
        {
            continue;
        }
        let after = after.trim_start();
        if after.starts_with('{') {
            sites.push(Site::Block);
        } else if after.starts_with("impl") || after.starts_with("trait") {
            sites.push(Site::Impl);
        } else if let Some(rest) = after.strip_prefix("extern") {
            let rest = rest.trim_start();
            let rest = match rest.strip_prefix('"') {
                Some(abi) => abi.split_once('"').map_or("", |(_, tail)| tail),
                None => rest,
            }
            .trim_start();
            if rest.starts_with('{') {
                sites.push(Site::ExternBlock);
            } else if rest.strip_prefix("fn").is_some_and(names_a_function) {
                sites.push(Site::Function);
            }
        } else if after.strip_prefix("fn").is_some_and(names_a_function) {
            sites.push(Site::Function);
        }
    }
    sites
}

/// Whether the comment lines directly above a site say why it is sound: `// SAFETY:` for a block,
/// an impl or an extern block, and a `# Safety` section of the docs for a function. Only the
/// unbroken run of comment and attribute lines above counts, so the comment of the site before
/// it, with code between, does not cover this one. A statement that begins on an earlier line
/// (`let x =` with the block on the next) takes the comment above its first line.
fn is_documented(above: &[&str], site: Site) -> bool {
    let wanted = if site == Site::Function {
        "# Safety"
    } else {
        "SAFETY:"
    };
    let mut above = above;
    while let Some((last, before)) = above.split_last()
        && last.trim_end().ends_with('=')
    {
        above = before;
    }
    for line in above.iter().rev() {
        let line = line.trim();
        if let Some(comment) = line.strip_prefix("//") {
            if comment.contains(wanted) {
                return true;
            }
        } else if !line.starts_with("#[") {
            return false;
        }
    }
    false
}

/// The line number and kind of each site in `source` that does not say why it is sound.
fn undocumented_sites(source: &str) -> Vec<(usize, Site)> {
    let lines: Vec<&str> = source.lines().collect();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        for site in unsafe_sites(line) {
            if !is_documented(&lines[..index], site) {
                found.push((index + 1, site));
            }
        }
    }
    found
}

/// Every `.rs` file under a directory.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn rust_files(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory).expect("a source directory") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// `bravebot-voice` has a module for each platform's audio calls, and the compiler reads only the
/// one for the host, so clippy's `undocumented_unsafe_blocks` would leave the other two unread.
/// This reads every file as text, so the Windows module is held to the same rule on a macOS or
/// Linux host. The audio modules must be among the files with sites, so a rename or a move that
/// stops this reading them fails here and does not pass on an empty set.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn every_unsafe_site_in_the_voice_crate_says_why_it_is_sound() {
    let mut missing = Vec::new();
    let mut with_sites = BTreeSet::new();
    for path in rust_files(&workspace().join("crates/voice/src")) {
        let source = std::fs::read_to_string(&path).expect("a source file");
        let name = path
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        if source.lines().any(|line| !unsafe_sites(line).is_empty()) {
            with_sites.insert(name.clone());
        }
        for (line, site) in undocumented_sites(&source) {
            missing.push(format!("{name}:{line} ({site:?})"));
        }
    }
    for module in ["audio_linux.rs", "audio_macos.rs", "audio_windows.rs"] {
        assert!(
            with_sites.contains(module),
            "{module} has no `unsafe` site this test could read, so it checked nothing there"
        );
    }
    assert!(
        missing.is_empty(),
        "these sites have no `// SAFETY:` comment directly above them, or for an `unsafe fn` no \
         `# Safety` section in its docs: {missing:?}"
    );
}

/// The scanner finds every kind of site, including the ones a search for `unsafe {` misses, and
/// takes only the comment that belongs to a site.
#[test]
fn a_voice_site_with_no_comment_of_its_own_is_found_in_each_shape_it_takes() {
    let undocumented = |source: &str| -> Vec<(usize, Site)> { undocumented_sites(source) };

    assert_eq!(
        undocumented("fn f() {\n    unsafe { g() };\n}\n"),
        [(2, Site::Block)]
    );
    assert_eq!(
        undocumented("struct S(*mut u8);\nunsafe impl Send for S {}\n"),
        [(2, Site::Impl)]
    );
    assert_eq!(undocumented("unsafe fn f() {}\n"), [(1, Site::Function)]);
    assert_eq!(
        undocumented("unsafe extern \"C\" fn f() {}\n"),
        [(1, Site::Function)]
    );
    assert_eq!(
        undocumented("#[link(name = \"x\")]\nunsafe extern \"C\" {\n    fn g();\n}\n"),
        [(2, Site::ExternBlock)]
    );
    // A comment belongs to the one site below it. The next site, after code, has none.
    assert_eq!(
        undocumented("// SAFETY: first.\nunsafe { a() };\nunsafe { b() };\n"),
        [(3, Site::Block)]
    );
    // A function's contract is its docs, not a comment inside it, and a plain comment above it is
    // not that.
    assert_eq!(
        undocumented("// SAFETY: the caller keeps it valid.\nunsafe fn f() {}\n"),
        [(2, Site::Function)]
    );
    // The lint name and a comment that mentions the keyword are not sites.
    assert!(
        undocumented("#[allow(unsafe_code, reason = \"x\")]\n// an unsafe { } note\n").is_empty()
    );
}

/// What the scanner accepts is what the three platform modules write: a comment above the
/// statement, a `nosemgrep` line or an attribute between the comment and the site, a statement
/// continued onto the line of the block, and docs with a `# Safety` section. A function pointer
/// type is not a site.
#[test]
fn a_voice_site_with_a_comment_above_it_in_the_shapes_the_modules_use_is_accepted() {
    let documented = [
        "// SAFETY: why.\nlet x = unsafe { f() };\n",
        "// SAFETY: why.\n// and more.\nunsafe {\n    f();\n}\n",
        "// SAFETY: why.\n// nosemgrep: rule\nunsafe { f() };\n",
        "// SAFETY: why.\nlet samples =\n    unsafe { f() };\n",
        "// SAFETY: why.\n#[link(name = \"x\")]\nunsafe extern \"C\" {\n}\n",
        "// SAFETY: why.\nunsafe impl Send for S {}\n",
        "/// Docs.\n///\n/// # Safety\n///\n/// The caller.\nunsafe fn f() {}\n",
        "/// # Safety\n/// The caller.\nunsafe extern \"C\" fn f() {}\n",
        "type F = unsafe extern \"C\" fn(*mut u8) -> i32;\ntype G = unsafe fn(u8);\n",
    ];
    for source in documented {
        assert_eq!(undocumented_sites(source), [], "found in:\n{source}");
    }
}

/// A reader that accepts the wrong shapes enforces nothing, and the wrong shapes are the ones a
/// crate skipping the rule would have: an `allow` at the root, the attribute named in prose, the
/// attribute on one item rather than on the crate, and the attribute inside a module, which says
/// nothing about the crate around it.
#[test]
fn allowing_unsafe_at_a_root_is_not_a_declaration() {
    assert_eq!(declaration("#![allow(unsafe_code)]\n"), Declaration::Absent);
    assert_eq!(
        declaration("//! This crate has #![forbid(unsafe_code)].\n"),
        Declaration::Absent
    );
    assert_eq!(
        declaration("#[forbid(unsafe_code)]\nfn f() {}\n"),
        Declaration::Absent
    );
    assert_eq!(
        declaration("mod inner {\n    #![forbid(unsafe_code)]\n}\n"),
        Declaration::Absent
    );
    assert_eq!(
        declaration("//! Docs.\n\n#![no_std]\n#![warn(missing_docs)]\n#![forbid(unsafe_code)]\n"),
        Declaration::Forbidden
    );
    assert_eq!(
        declaration("#![deny(unsafe_code, unused_crate_dependencies)] // why\n"),
        Declaration::Denied
    );
}

/// A site that allows unsafe code is found whether its attribute is on one line or wrapped over
/// several, and an allow of another lint beside it is not one. A reader of the single-line form
/// alone stops finding the sites whose reason is long enough for rustfmt to wrap, and the rule
/// above then calls a crate that has them an exemption-free one.
#[test]
fn an_exemption_is_found_on_one_line_or_wrapped_and_only_for_unsafe_code() {
    let exempting = [
        "#[allow(unsafe_code)]\nfn f() {}\n",
        "    #[allow(unsafe_code, reason = \"a call\")]\n    fn f() {}\n",
        "#[allow(\n    unsafe_code,\n    reason = \"a call\"\n)]\nfn f() {}\n",
        "#[allow(\n    clippy::too_many_arguments,\n    unsafe_code,\n    reason = \"a call\"\n)]\n",
    ];
    for source in exempting {
        assert!(allows_unsafe_code(source), "not found in:\n{source}");
    }

    let not_exempting = [
        "#[allow(dead_code)]\nfn f() {}\n",
        "#[allow(\n    dead_code,\n    reason = \"a call\"\n)]\nfn unsafe_code() {}\n",
        "#[deny(unsafe_code)]\nfn f() {}\n",
        "// #[allow(unsafe_code)] is how a site says it\nfn f() {}\n",
    ];
    for source in not_exempting {
        assert!(!allows_unsafe_code(source), "found in:\n{source}");
    }
}
