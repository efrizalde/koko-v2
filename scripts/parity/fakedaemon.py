#!/usr/bin/env python3
"""Seeded fake kokod for parity captures (stdlib only).

HTTP POST /session + WebSocket JSON-RPC on 127.0.0.1:<port>
(default 44173), answering the boot sequence with the M2/M3 seed
(projects Alpha/Beta/Gamma, fixed thread ids, transcript fixture
turns) and empty/generic shapes for everything else. State is
canned; mutations return ok. This is the CI port of the local
bitmap-harness fakedaemon (parity-new/src/fakedaemon.rs in the
rescore worktree); the seed is byte-for-byte the same data so
seeded DirectWrite numbers compare against the bitmap floor.

Usage: fakedaemon.py [port]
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


def thread(n, proj, title, status, seq, pinned):
    return {"id": tid(n), "project_id": proj, "title": title,
            "provider": {"kind": "claude-code", "instance": "default"},
            "status": status, "pinned": pinned,
            "created_at": "2026-12-09T00:00:00Z",
            "updated_at": "2026-12-09T12:00:00Z", "last_seq": seq}


def projects():
    return {"projects": [
        project("alpha", "Alpha Service", "/seed/alpha"),
        project("beta", "Beta Mobile", "/seed/beta"),
        project("gamma", "Gamma Experiments With A Long Project Name",
                "/seed/gamma"),
    ]}


def threads():
    free = "00000000-0000-0000-0000-000000000001"
    return {"threads": [
        thread(3, "alpha", "Investigate p99 latency", "idle", 30, True),
        thread(2, "alpha",
               "Add retry backoff to the payment webhook handler "
               "and cover it with tests", "idle", 29, False),
        thread(1, "alpha", "Fix the flaky checkout test", "idle", 28, False),
        thread(11, "alpha", "Approval fixture", "awaiting-approval", 27, False),
        thread(12, "alpha", "Streaming fixture", "running", 26, False),
        thread(13, "alpha", "Transcript parity fixture", "idle", 25, False),
        thread(4, "beta", "Turn that will fail without a provider",
               "failed", 24, False),
        thread(5, "beta", "Offline queue for uploads", "idle", 23, False),
        thread(6, "beta", "Crash on rotation in the photo picker",
               "idle", 22, False),
        thread(7, "gamma", "Spike: on-device summarization", "idle", 21, False),
        thread(8, "gamma", "Prototype the new onboarding flow",
               "idle", 20, False),
        thread(101, free, "Quick question about lifetimes", "idle", 19, False),
        thread(102, free, "Brainstorm names for the release",
               "idle", 18, False),
    ], "activity": [], "head_seq": 100,
        "archived": [{"project_id": "alpha", "count": 1}]}


def transcript():
    turns = [
        ("Can we ship the column without the code change?",
         "Yes. The column is nullable and unused until the "
         "compare-and-swap lands, so the migration can go out first "
         "and bake for a day. That also gives the backfill time to "
         "finish on the large tenant tables.", "2026-12-09T09:12:00Z"),
        ("How long does the backfill take?",
         "About 11 minutes for 2.1M rows at 500 rows per batch with "
         "the 50 ms pause. Without the pause it finishes in 3 minutes "
         "but holds row locks long enough to spike checkout latency, "
         "so keep the pause.", "2026-12-09T09:14:00Z"),
        ("Should the webhook return 200 on a lost CAS?",
         "Yes — a lost compare-and-swap means the order is already in "
         "a terminal state, which is a successful delivery from the "
         "provider's perspective. Returning 5xx would trigger retries "
         "that can never succeed.", "2026-12-09T09:15:00Z"),
        ("What about metrics?",
         "Added a counter `orders_cas_conflict_total` labelled by "
         "writer. If it stays near zero after rollout, the race is "
         "gone; a spike would mean a writer we missed.",
         "2026-12-09T09:16:00Z"),
    ]
    out = []
    for i, (q, a, at) in enumerate(turns):
        seq = i * 3 + 1
        out.append({"role": "user", "id": "u%d" % i, "turn_id": "t%d" % i,
                    "seq": seq, "at": at,
                    "message": {"parts": [{"type": "text", "text": q}]}})
        out.append({"role": "assistant", "id": "a%d" % i,
                    "turn_id": "t%d" % i, "seq": seq + 1, "at": at,
                    "segment": 0, "text": a, "complete": True})
        out.append({"role": "turn_summary", "turn_id": "t%d" % i,
                    "seq": seq + 2, "at": at, "stop_reason": "end_turn",
                    "usage": {}, "duration_ms": 60000,
                    "terminal_message_id": "a%d" % i})
    return out


def result(method, params):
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
        return threads()
    if method == "events.subscribe":
        return {"subscription_id": "sub-1", "head_seq": 100}
    if method == "threads.get":
        want = params.get("thread_id") or ""
        row = next((r for r in threads()["threads"] if r["id"] == want),
                   {"id": want, "title": "", "project_id": "alpha"})
        entries = transcript() if want == tid(13) else []
        return {"thread": row, "transcript": entries, "as_of_seq": 100,
                "notes": None}
    if method == "providers.list":
        return {"providers": [{"kind": "claude-code", "name": "Claude Code",
                               "available": True}]}
    if method == "providers.accounts.list":
        return {"accounts": []}
    if method == "providers.accounts.catalog":
        return {"models": [], "efforts": []}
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


def handle_ws(conn, buf):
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
                             "result": result(method, params)}
                    ws_send(conn, 0x1, json.dumps(reply).encode("utf-8"))
    except (ConnectionError, OSError) as exc:
        log("ws ended: %s" % exc)
    log("ws closed")


def handle(conn):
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
            handle_ws(conn, rest)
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
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(16)
    log("fakedaemon listening on 127.0.0.1:%d" % port)
    while True:
        conn, _ = server.accept()
        threading.Thread(target=handle, args=(conn,), daemon=True).start()


if __name__ == "__main__":
    main()
