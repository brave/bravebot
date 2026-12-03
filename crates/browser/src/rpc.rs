//! The JSON-RPC error reply and the codes the host and the server answer with.

use serde_json::{Value, json};

/// JSON-RPC's code for a request the server could not act on.
pub(crate) const SERVER_ERROR: i64 = -32000;

/// JSON-RPC's code for a line that is not JSON.
pub(crate) const PARSE_ERROR: i64 = -32700;

/// JSON-RPC's code for JSON that is not a request object.
pub(crate) const INVALID_REQUEST: i64 = -32600;

/// A JSON-RPC error reply to the request with `id`.
pub(crate) fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reply names the protocol version, echoes the id it was given, and holds the code and
    /// the message under `error`, each in its own member.
    #[test]
    fn an_error_reply_holds_the_id_the_code_and_the_message_each_in_its_member() {
        assert_eq!(
            error(&json!("abc"), INVALID_REQUEST, "not a request"),
            json!({
                "jsonrpc": "2.0",
                "id": "abc",
                "error": {"code": -32600, "message": "not a request"},
            })
        );
        assert_eq!(
            error(&Value::Null, PARSE_ERROR, "not JSON"),
            json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": "not JSON"},
            })
        );
    }

    /// The codes are the ones JSON-RPC 2.0 assigns, which a client reads.
    #[test]
    fn the_codes_are_the_ones_json_rpc_assigns() {
        assert_eq!(SERVER_ERROR, -32000);
        assert_eq!(PARSE_ERROR, -32700);
        assert_eq!(INVALID_REQUEST, -32600);
    }
}
