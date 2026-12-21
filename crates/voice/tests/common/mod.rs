//! Shared by the two test files that state a proxy for their own process.

/// Every variable the transport reads a proxy or its exceptions from, in both cases.
const PROXY_VARIABLES: [&str; 8] = [
    "ALL_PROXY",
    "all_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "NO_PROXY",
    "no_proxy",
];

/// Remove the proxy variables from this process's environment, so the proxy a test states with
/// `Transport::settle` is the one in effect whatever the shell that started the test exported.
/// The transport reads the environment before a stated value (NET-8), so a variable left in place
/// replaces the stand-in. Call it before anything resolves the transport.
pub fn without_proxy_variables() {
    for name in PROXY_VARIABLES {
        // SAFETY: the test file that calls this holds one test, so the process has no other test
        // thread, and nothing has started a thread of its own or read the environment yet.
        unsafe { std::env::remove_var(name) };
    }
}
