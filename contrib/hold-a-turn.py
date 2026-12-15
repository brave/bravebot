#!/usr/bin/env python3
"""A model backend that never answers a turn naming HOLD below.

Stands in for `BRAVE_AI_CHAT_ENDPOINT` so `contrib/README.md`'s worked example of a question
asked beside a running turn can be captured by anyone, not only re-read from
`crates/ui-bridge/tests/asking_aside.rs`'s test-only fixture. Prints the endpoint to point that
variable at, then serves until killed.
"""

import http.server
import json
import socketserver
import sys
import threading

HOLD = "tell me something that takes a while"
BTW_QUESTION = "why does fetch_page give up so soon"
BTW_REPLY = "Nobody asked it to retry."
TURN_REPLY = "fetch_page makes one attempt."

# Follows the prompt in the conversation (INSTR-9); not part of what this stand-in reads a
# request's last message from.
SCRATCH_NOTE = "The scratch directory of this session is"


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args):
        pass

    def do_GET(self):
        body = json.dumps(
            [
                {
                    "key": "stub-model",
                    "display_name": "Stub",
                    "capabilities": ["tools"],
                    "options": {
                        "access": "basic_and_premium",
                        "long_conversation_warning_character_limit": 400_000,
                    },
                }
            ]
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        asked = json.loads(self.rfile.read(length) or b"{}")
        messages = asked.get("messages", [])
        last = next(
            (m for m in reversed(messages) if SCRATCH_NOTE not in json.dumps(m)),
            {},
        )
        text = json.dumps(last)

        if HOLD in text:
            threading.Event().wait()

        reply = BTW_REPLY if BTW_QUESTION in text else TURN_REPLY
        chunk = json.dumps(
            {
                "id": "c1",
                "object": "chat.completion.chunk",
                "model": "stub-model",
                "choices": [
                    {
                        "index": 0,
                        "delta": {"role": "assistant", "content": reply},
                        "finish_reason": "stop",
                    }
                ],
                "usage": {"prompt_tokens": 10, "completion_tokens": 1},
            }
        )
        payload = f"data: {chunk}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class Server(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True


def main():
    server = Server(("127.0.0.1", 0), Handler)
    print(f"http://127.0.0.1:{server.server_port}")
    sys.stdout.flush()
    server.serve_forever()


if __name__ == "__main__":
    main()
