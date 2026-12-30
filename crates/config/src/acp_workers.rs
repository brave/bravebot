//! The external agent workers a person declares under `acpWorkers` (WORKER-7).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

/// How long one prompt to a worker may take where its declaration names no other time.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

/// The longest time a declaration may give one prompt.
pub const LONGEST_TIMEOUT_SECS: u64 = 3600;

/// One declared worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    /// The program, as an absolute path, and its arguments.
    pub command: Vec<String>,
    /// The names of the variables of this process's environment the worker is given.
    pub env: Vec<String>,
    /// Files outside the workspace it may read, each an absolute path.
    pub reads: Vec<PathBuf>,
    /// The hosts it may reach. Empty means it has no network.
    pub allowed_hosts: Vec<String>,
    /// How long one prompt may take.
    pub timeout: Duration,
}

/// The workers `block` declares. An entry with anything wrong in it is left out whole, since a
/// worker started with less or more than was written is not the one the person declared.
pub(crate) fn read(block: &serde_json::Map<String, serde_json::Value>) -> BTreeMap<String, Worker> {
    block
        .iter()
        .filter(|(alias, _)| is_alias(alias))
        .filter_map(|(alias, value)| Some((alias.clone(), entry(value)?)))
        .collect()
}

/// Whether `alias` is a name a worker may be declared under.
pub fn is_alias(alias: &str) -> bool {
    !alias.is_empty()
        && alias.len() <= 64
        && alias
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn entry(value: &serde_json::Value) -> Option<Worker> {
    let fields = value.as_object()?;
    let known = ["command", "env", "reads", "allowedHosts", "timeoutSeconds"];
    if fields.keys().any(|key| !known.contains(&key.as_str())) {
        return None;
    }
    let words = |key: &str| -> Option<Vec<String>> {
        match fields.get(key) {
            None => Some(Vec::new()),
            Some(value) => value
                .as_array()?
                .iter()
                .map(|word| word.as_str().map(str::to_string))
                .collect(),
        }
    };
    let command = words("command")?;
    if !PathBuf::from(command.first()?).is_absolute() {
        return None;
    }
    let env = words("env")?;
    if !env.iter().all(|name| crate::mcp::is_variable_name(name)) {
        return None;
    }
    let reads: Vec<PathBuf> = words("reads")?.into_iter().map(PathBuf::from).collect();
    if !reads.iter().all(|path| path.is_absolute()) {
        return None;
    }
    let timeout = match fields.get("timeoutSeconds") {
        None => DEFAULT_TIMEOUT,
        Some(value) => Duration::from_secs(
            value
                .as_u64()
                .filter(|seconds| (1..=LONGEST_TIMEOUT_SECS).contains(seconds))?,
        ),
    };
    Some(Worker {
        command,
        env,
        reads,
        allowed_hosts: words("allowedHosts")?,
        timeout,
    })
}
