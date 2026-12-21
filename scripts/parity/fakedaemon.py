#!/usr/bin/env python3
"""Seeded fake kokod for parity captures (stdlib only).

HTTP POST /session + WebSocket JSON-RPC on 127.0.0.1:<port>
(default 44173), answering the boot sequence with the M2/M3 seed
(projects Alpha/Beta/Gamma, fixed thread ids, transcript fixture
turns, provider catalog) and empty/generic shapes for everything
else. State is canned; mutations return ok. This is the CI port
of the local bitmap-harness fakedaemon (parity-new/src/
fakedaemon.rs in the rescore worktree).

The parity/ references were captured per milestone against a
seed that changed between passes, so no single seed state
matches every reference: the M2 sidebar shots predate the M3
fixture threads (Alpha shows three threads and the Recents
section fits), the M3 transcript shot orders Alpha by fixture
recency, and the M4 composer shots show Streaming second. The
profile argument selects the reference-era state per scene
instead of scoring one scene against another era's seed:

- full (default): every thread, transcript-era Alpha order.
- sidebar: no approval/streaming/transcript fixture threads,
  so Recents is on screen like the M2 selected reference.
- composer: Alpha in the M4 draft/model-picker order
  (Streaming second), same thread set as full.

Provider catalog contents mirror the model-picker reference
(agent order, Codex models) and the M4 new-app capture (Claude
Sonnet/Opus); model descriptions are reconstructed past the
reference's truncation point. The reference's Codex/GPT-6.1-Sol
composer default came from stored client defaults, not the
daemon, so the seeded chip still reads Claude Code/Default;
that gap is documented in docs/exact-fork-plan.md, not faked
here by relabelling the Claude catalog.

Usage: fakedaemon.py [port] [profile]
Point the app at it with KOKO_URL=http://127.0.0.1:<port>
KOKO_TOKEN=parity. Every RPC is logged to stdout (flush per line)
so a capture that never connected is visible in the job log.
"""

import base64
import hashlib
import json
import socket
import struct
import sys
import threading

WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"


def tid(n):
    return "01a2583e-0000-7000-8000-%012d" % n


def project(pid, name, path):
    return {"id": pid, "name": name, "path": path, "is_git": True,
            "created_at": "2026-12-09T00:00:00Z",
            "updated_at": "2026-12-09T00:00:00Z"}


PROFILES = ("full", "sidebar", "composer")


def thread(n, proj, title, status, seq, pinned, updated="12:00"):
    return {"id": tid(n), "project_id": proj, "title": title,
            "provider": {"kind": "claude-code", "instance": "default"},
            "status": status, "pinned": pinned,
            "created_at": "2026-12-09T00:00:00Z",
            "updated_at": "2026-12-09T%s:00Z" % updated,
            "last_seq": seq}


def projects():
    return {"projects": [
        project("alpha", "Alpha Service", "/seed/alpha"),
        project("beta", "Beta Mobile", "/seed/beta"),
        project("gamma", "Gamma Experiments With A Long Project Name",
                "/seed/gamma"),
    ]}


def threads(profile="full"):
    free = "00000000-0000-0000-0000-000000000001"
    # Sidebar order is pinned, then updated_at, then last_seq.
    # The composer-era Alpha order (Streaming second) is the
    # only profile difference besides the sidebar thread set;
    # Investigate stays first on its pin either way.
    alpha_updated = {}
    if profile == "composer":
        alpha_updated = {12: "12:05", 2: "12:04", 1: "12:03",
                         11: "12:02", 13: "12:01"}
    rows = [
        thread(3, "alpha", "Investigate p99 latency", "idle", 30, True),
        thread(2, "alpha",
               "Add retry backoff to the payment webhook handler "
               "and cover it with tests", "idle", 29, False,
               alpha_updated.get(2, "12:00")),
        thread(1, "alpha", "Fix the flaky checkout test", "idle", 28,
               False, alpha_updated.get(1, "12:00")),
    ]
    if profile != "sidebar":
        # M3 fixture threads; absent from the M2 sidebar seed,
        # where their rows push Recents off the 820px frame.
        rows += [
            thread(11, "alpha", "Approval fixture",
                   "awaiting-approval", 27, False,
                   alpha_updated.get(11, "12:00")),
            thread(12, "alpha", "Streaming fixture", "running", 26,
                   False, alpha_updated.get(12, "12:00")),
            thread(13, "alpha", "Transcript parity fixture", "idle",
                   25, False, alpha_updated.get(13, "12:00")),
        ]
    rows += [
        thread(4, "beta", "Turn that will fail without a provider",
               "failed", 24, False),
        thread(5, "beta", "Offline queue for uploads", "idle", 23, False),
        thread(6, "beta", "Crash on rotation in the photo picker",
               "idle", 22, False),
        thread(7, "gamma", "Spike: on-device summarization", "idle", 21, False),
        thread(8, "gamma", "Prototype the new onboarding flow",
               "idle", 20, False),
        # Recents/Continue order in every reference that shows
        # them is Brainstorm before Quick question.
        thread(102, free, "Brainstorm names for the release",
               "idle", 19, False, "12:02"),
        thread(101, free, "Quick question about lifetimes", "idle",
               18, False, "12:01"),
    ]
    return {"threads": rows, "activity": [], "head_seq": 100,
            "archived": [{"project_id": "alpha", "count": 1}]}


def transcript():
    turns = [
        ("Can we ship the column without the code change?",
         "Yes. The column is nullable and unused until the "
         "compare-and-swap lands, so the migration can go out first "
         "and bake for a day. That also gives the backfill time to "
         "finish on the large tenant tables.",
         "2026-12-09T09:12:00Z", "2026-12-09T09:13:00Z"),
        ("How long does the backfill take?",
         "About 11 minutes for 2.1M rows at 500 rows per batch with "
         "the 50 ms pause. Without the pause it finishes in 3 minutes "
         "but holds row locks long enough to spike checkout latency, "
         "so keep the pause.",
         "2026-12-09T09:13:00Z", "2026-12-09T09:14:00Z"),
        ("Should the webhook return 200 on a lost CAS?",
         "Yes — a lost compare-and-swap means the order is already in "
         "a terminal state, which is a successful delivery from the "
         "provider's perspective. Returning 5xx would trigger retries "
         "that can never succeed.",
         "2026-12-09T09:14:00Z", "2026-12-09T09:15:00Z"),
        ("What about metrics?",
         "Added a counter `orders_cas_conflict_total` labelled by "
         "writer. If it stays near zero after rollout, the race is "
         "gone; a spike would mean a writer we missed.",
         "2026-12-09T09:15:00Z", "2026-12-09T09:16:00Z"),
    ]
    out = []
    for i, (q, a, user_at, at) in enumerate(turns):
        seq = i * 3 + 1
        out.append({"role": "user", "id": "u%d" % i, "turn_id": "t%d" % i,
                    "seq": seq, "at": user_at,
                    "message": {"parts": [{"type": "text", "text": q}]}})
        out.append({"role": "assistant", "id": "a%d" % i,
                    "turn_id": "t%d" % i, "seq": seq + 1, "at": at,
                    "segment": 0, "text": a, "complete": True})
        out.append({"role": "turn_summary", "turn_id": "t%d" % i,
                    "seq": seq + 2, "at": at, "stop_reason": "end_turn",
                    "usage": {}, "duration_ms": 60000,
                    "terminal_message_id": "a%d" % i})
    return out


def model(mid, name, description, efforts, is_default=False):
    return {"id": mid, "display_name": name,
            "description": description, "efforts": efforts,
            "default_effort": efforts[0] if efforts else None,
            "is_default": is_default}


CODEX_EFFORTS = ["low", "medium", "high", "xhigh", "max", "ultra"]
CLAUDE_EFFORTS = ["low", "medium", "high", "xhigh", "max"]


def provider_status(kind):
    """One ProviderStatus, as providers.list/catalog return it.

    Agent order and Codex models mirror the model-picker
    reference; Claude models mirror the M4 new-app capture
    (Sonnet, then Opus). No Claude model is marked default:
    the seeded target has no model pick, and a catalog default
    would rename the chip from Claude Code to that model on
    every scene, which no reference shows. Other agents carry
    no models; their catalogs were never captured.
    """
    catalogs = {
        "codex": ("Codex", CODEX_EFFORTS, [
            model("gpt-6.1-sol", "GPT-6.1-Sol",
                  "Latest workhorse model for coding",
                  CODEX_EFFORTS, is_default=True),
            model("gpt-6-astra", "GPT-6-Astra",
                  "Frontier intelligence for the most demanding work",
                  CODEX_EFFORTS),
            model("gpt-6-sol", "GPT-6-Sol",
                  "Previous generation workhorse model",
                  CODEX_EFFORTS),
            model("gpt-6-luna", "GPT-6-Luna",
                  "Fast and affordable model for everyday tasks",
                  CODEX_EFFORTS),
            model("gpt-5.6-sol", "GPT-5.6-Sol",
                  "Older generation workhorse model",
                  CODEX_EFFORTS),
            model("gpt-5.6-terra", "GPT-5.6-Terra",
                  "Older balanced model for straightforward work",
                  CODEX_EFFORTS),
        ]),
        "claude-code": ("Claude Code", CLAUDE_EFFORTS, [
            model("sonnet", "Sonnet",
                  "Balanced model for everyday coding",
                  CLAUDE_EFFORTS),
            model("opus", "Opus",
                  "Most capable model for complex work",
                  CLAUDE_EFFORTS),
        ]),
        "opencode": ("OpenCode", [], []),
        "pi": ("pi", [], []),
        "omp": ("Oh My Pi", [], []),
        "cursor": ("Cursor", [], []),
        "antigravity": ("Antigravity", [], []),
        "grok-build": ("Grok Build", [], []),
    }
    name, efforts, models = catalogs.get(kind, (kind, [], []))
    return {"kind": kind, "display_name": name, "available": True,
            "supported_permission_modes": ["supervised",
                                           "accept-edits", "auto",
                                           "full-access"],
            "supports_model_switch": True,
            "supports_effort_switch": True,
            "supported_efforts": efforts, "models": models,
            "instances": ["default"]}


AGENT_KINDS = ["codex", "claude-code", "opencode", "pi", "omp",
               "cursor", "antigravity", "grok-build"]


def providers():
    return {"providers": [provider_status(k) for k in AGENT_KINDS]}


def accounts():
    return {"accounts": [
        {"provider": {"kind": k, "instance": "default"},
         "name": provider_status(k)["display_name"],
         "status": "signed_in", "is_default": True}
        for k in AGENT_KINDS]}


def result(method, params, profile="full"):
    if method == "daemon.info":
        return {"version": "0.3.2", "protocol_version": 1,
                "environment_id": "parity", "hostname": "parity",
                "os": "linux", "arch": "x86_64",
                "data_dir": "/tmp/parity-new/data", "scopes": [],
                "started_at": "2026-12-20T00:00:00Z",
                "machine_id": "127.0.0.1"}
    if method == "projects.list":
        return projects()
    if method == "threads.list":
        return threads(profile)
    if method == "events.subscribe":
        return {"subscription_id": "sub-1", "head_seq": 100}
    if method == "threads.get":
        want = params.get("thread_id") or ""
        row = next((r for r in threads(profile)["threads"]
                    if r["id"] == want),
                   {"id": want, "title": "", "project_id": "alpha"})
        entries = transcript() if want == tid(13) else []
        return {"thread": row, "transcript": entries, "as_of_seq": 100,
                "notes": None}
    if method == "providers.list":
        return providers()
    if method == "providers.accounts.list":
        return accounts()
    if method == "providers.accounts.catalog":
        # The result is one ProviderStatus for the requested
        # account's kind, not a {models, efforts} wrapper.
        kind = (params.get("provider") or {}).get("kind") or ""
        return provider_status(kind)
    if method == "spaces.list":
        return {"spaces": []}
    if method == "network.status":
        return {"enabled": False, "machines": []}
    if method == "schedules.list":
        return {"schedules": []}
    if method == "notes.list":
        return {"notes": []}
    if method == "tasks.items.list":
        return {"items": []}
    if method == "sessions.scan_projects":
        return {"projects": []}
    if method == "settings.get":
        return {}
    if method == "threads.search":
        return {"hits": []}
    if method == "queue.list":
        return {"items": []}
    if method == "skills.list":
        return {"skills": []}
    if method == "files.search":
        return {"files": []}
    if method.endswith(".list"):
        return {"items": []}
    return {}


def log(msg):
    print(msg, flush=True)


def read_exact(conn, buf, n):
    while len(buf) < n:
        chunk = conn.recv(65536)
        if not chunk:
            raise ConnectionError("closed")
        buf += chunk
    return buf[:n], buf[n:]


def ws_send(conn, opcode, payload):
    head = bytes([0x80 | opcode])
    if len(payload) < 126:
        head += bytes([len(payload)])
    elif len(payload) <= 0xFFFF:
        head += b"\x7e" + struct.pack(">H", len(payload))
    else:
        head += b"\x7f" + struct.pack(">Q", len(payload))
    conn.sendall(head + payload)


def handle_ws(conn, buf, profile):
    """buf holds bytes already read past the upgrade headers."""
    log("ws connected")
    fragments = b""
    try:
        while True:
            head, buf = read_exact(conn, buf, 2)
            fin = head[0] & 0x80
            opcode = head[0] & 0x0F
            masked = head[1] & 0x80
            length = head[1] & 0x7F
            if length == 126:
                raw, buf = read_exact(conn, buf, 2)
                length = struct.unpack(">H", raw)[0]
            elif length == 127:
                raw, buf = read_exact(conn, buf, 8)
                length = struct.unpack(">Q", raw)[0]
            mask = b""
            if masked:
                mask, buf = read_exact(conn, buf, 4)
            payload, buf = read_exact(conn, buf, length)
            if masked:
                payload = bytes(b ^ mask[i % 4]
                                for i, b in enumerate(payload))
            if opcode == 0x8:  # close
                ws_send(conn, 0x8, b"")
                break
            if opcode == 0x9:  # ping
                ws_send(conn, 0xA, payload)
                continue
            if opcode in (0x1, 0x2, 0x0):
                fragments += payload
                if not fin:
                    continue
                text, fragments = fragments, b""
                try:
                    req = json.loads(text.decode("utf-8"))
                except (ValueError, UnicodeDecodeError):
                    continue
                method = req.get("method") or ""
                params = req.get("params") or {}
                log("rpc %s params=%s" % (method, json.dumps(params)))
                if "id" in req:
                    reply = {"jsonrpc": "2.0", "id": req["id"],
                             "result": result(method, params, profile)}
                    ws_send(conn, 0x1, json.dumps(reply).encode("utf-8"))
    except (ConnectionError, OSError) as exc:
        log("ws ended: %s" % exc)
    log("ws closed")


def handle(conn, profile):
    try:
        buf = b""
        while b"\r\n\r\n" not in buf:
            chunk = conn.recv(65536)
            if not chunk:
                return
            buf += chunk
        head, _, rest = buf.partition(b"\r\n\r\n")
        text = head.decode("latin-1")
        log("http %s" % text.splitlines()[0])
        headers = {}
        for line in text.splitlines()[1:]:
            if ":" in line:
                key, _, value = line.partition(":")
                headers[key.strip().lower()] = value.strip()
        if headers.get("upgrade", "").lower() == "websocket":
            accept = base64.b64encode(hashlib.sha1(
                (headers["sec-websocket-key"] + WS_GUID).encode("ascii")
            ).digest()).decode("ascii")
            conn.sendall((
                "HTTP/1.1 101 Switching Protocols\r\n"
                "Upgrade: websocket\r\n"
                "Connection: Upgrade\r\n"
                "Sec-WebSocket-Accept: %s\r\n\r\n" % accept
            ).encode("ascii"))
            handle_ws(conn, rest, profile)
            return
        body = b'{"ticket":"parity"}'
        conn.sendall(
            b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n"
            b"content-length: %d\r\nconnection: close\r\n\r\n%s"
            % (len(body), body))
    except (ConnectionError, OSError, KeyError) as exc:
        log("handle ended: %s" % exc)
    finally:
        try:
            conn.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        conn.close()


def main():
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 44173
    profile = sys.argv[2] if len(sys.argv) > 2 else "full"
    if profile not in PROFILES:
        print("error: unknown profile %r (want one of %s)"
              % (profile, ", ".join(PROFILES)), file=sys.stderr)
        return 2
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(16)
    log("fakedaemon listening on 127.0.0.1:%d profile=%s"
        % (port, profile))
    while True:
        conn, _ = server.accept()
        threading.Thread(target=handle, args=(conn, profile),
                         daemon=True).start()


if __name__ == "__main__":
    sys.exit(main())
