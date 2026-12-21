#!/usr/bin/env python3
"""Self-tests for scripts/parity/fakedaemon.py seed profiles.

Stdlib only. The seed is checked against the reference states it
claims to mirror (sidebar/composer/transcript Alpha order,
Recents order, model-picker agent/model order, transcript
footer times), and the server is exercised over a real socket:
session POST, WebSocket upgrade, masked JSON-RPC frames.

Usage: python3 scripts/parity/test_fakedaemon.py
Exit 0 = all checks passed.
"""

import base64
import importlib.util
import json
import os
import socket
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
FAKE = os.path.join(HERE, "fakedaemon.py")

sys.dont_write_bytecode = True  # keep __pycache__ out of the tree
spec = importlib.util.spec_from_file_location("fakedaemon", FAKE)
fd = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fd)

pass_count = 0
fail_count = 0


def check(name, condition, detail=""):
    global pass_count, fail_count
    if condition:
        pass_count += 1
    else:
        fail_count += 1
        print("FAIL: %s %s" % (name, detail), file=sys.stderr)


def sidebar_order(rows):
    """The app's sort: pinned, then updated_at, then last_seq."""
    return [t["title"] for t in sorted(
        rows,
        key=lambda t: (t["pinned"], t["updated_at"], t["last_seq"]),
        reverse=True)]


def alpha_titles(profile):
    return sidebar_order(
        [t for t in fd.threads(profile)["threads"]
         if t["project_id"] == "alpha"])


def recents_titles(profile):
    free = [t for t in fd.threads(profile)["threads"]
            if t["project_id"].endswith("0001")]
    return [t["title"] for t in sorted(
        free, key=lambda t: (t["updated_at"], t["last_seq"]),
        reverse=True)]


def seed_checks():
    check("profiles are full/sidebar/composer",
          fd.PROFILES == ("full", "sidebar", "composer"),
          str(fd.PROFILES))
    # M2 selected reference: three Alpha threads, Recents fits.
    check("sidebar Alpha matches M2 reference",
          alpha_titles("sidebar") == [
              "Investigate p99 latency",
              "Add retry backoff to the payment webhook handler "
              "and cover it with tests",
              "Fix the flaky checkout test"],
          str(alpha_titles("sidebar")))
    # M3 rich-bottom reference order.
    check("full Alpha matches transcript reference",
          alpha_titles("full") == [
              "Investigate p99 latency",
              "Add retry backoff to the payment webhook handler "
              "and cover it with tests",
              "Fix the flaky checkout test",
              "Approval fixture",
              "Streaming fixture",
              "Transcript parity fixture"],
          str(alpha_titles("full")))
    # M4 draft/model-picker reference order (Streaming second).
    check("composer Alpha matches M4 references",
          alpha_titles("composer") == [
              "Investigate p99 latency",
              "Streaming fixture",
              "Add retry backoff to the payment webhook handler "
              "and cover it with tests",
              "Fix the flaky checkout test",
              "Approval fixture",
              "Transcript parity fixture"],
          str(alpha_titles("composer")))
    for profile in fd.PROFILES:
        check("recents order %s" % profile,
              recents_titles(profile) == [
                  "Brainstorm names for the release",
                  "Quick question about lifetimes"],
              str(recents_titles(profile)))
        ids = [t["id"] for t in fd.threads(profile)["threads"]]
        check("thread ids unique %s" % profile,
              len(ids) == len(set(ids)), str(ids))
    # Footer times in the rich-bottom reference: 9:12..9:16
    # (the 9:12 footer is the previous turn, framed at the top).
    stamps = [(e["role"], e["at"][11:16]) for e in fd.transcript()]
    check("transcript stamps match reference footers",
          stamps == [("user", "09:11"), ("assistant", "09:12"),
                     ("turn_summary", "09:12"),
                     ("user", "09:12"), ("assistant", "09:13"),
                     ("turn_summary", "09:13"), ("user", "09:13"),
                     ("assistant", "09:14"),
                     ("turn_summary", "09:14"), ("user", "09:14"),
                     ("assistant", "09:15"),
                     ("turn_summary", "09:15"), ("user", "09:15"),
                     ("assistant", "09:16"),
                     ("turn_summary", "09:16")],
          str(stamps))

    providers = fd.providers()["providers"]
    check("agent order matches model-picker reference",
          [p["kind"] for p in providers] == [
              "codex", "claude-code", "opencode", "pi", "omp",
              "cursor", "antigravity", "grok-build"],
          str([p["kind"] for p in providers]))
    check("agent display names match reference",
          [p["display_name"] for p in providers] == [
              "Codex", "Claude Code", "OpenCode", "pi", "Oh My Pi",
              "Cursor", "Antigravity", "Grok Build"],
          str([p["display_name"] for p in providers]))
    codex = fd.provider_status("codex")
    check("codex models match reference order",
          [m["display_name"] for m in codex["models"]] == [
              "GPT-6.1-Sol", "GPT-6-Astra", "GPT-6-Sol",
              "GPT-6-Luna", "GPT-5.6-Sol", "GPT-5.6-Terra"],
          str([m["display_name"] for m in codex["models"]]))
    # Descriptions must start with the reference's visible text
    # (the picker truncates at the same column).
    visible = ["Latest workhorse model for c",
               "Frontier intelligence for the m",
               "Previous generation workhors",
               "Fast and affordable model for",
               "Older generation workhorse m",
               "Older balanced model for strai"]
    check("codex descriptions extend the visible reference text",
          all(m["description"].startswith(v)
              for m, v in zip(codex["models"], visible)),
          str([m["description"] for m in codex["models"]]))
    check("codex default model is GPT-6.1-Sol at low effort",
          codex["models"][0]["is_default"]
          and codex["models"][0]["default_effort"] == "low"
          and len(codex["models"][0]["efforts"]) == 6,
          str(codex["models"][0]))
    claude = fd.provider_status("claude-code")
    check("claude models are Sonnet then Opus, none default",
          [m["display_name"] for m in claude["models"]]
          == ["Sonnet", "Opus"]
          and not any(m["is_default"] for m in claude["models"]),
          str(claude["models"]))
    check("supervised mode is offered (chip stays Ask for approval)",
          all("supervised" in p["supported_permission_modes"]
              for p in providers))
    check("accounts cover every agent, signed in, default",
          [(a["provider"]["kind"], a["status"], a["is_default"])
           for a in fd.accounts()["accounts"]]
          == [(k, "signed_in", True) for k in fd.AGENT_KINDS],
          str(fd.accounts()))

    # Dispatch: catalog answers one ProviderStatus for the
    # requested kind; threads.list honors the profile.
    catalog = fd.result(
        "providers.accounts.catalog",
        {"provider": {"kind": "codex", "instance": "default"}})
    check("catalog result is the codex ProviderStatus",
          catalog["kind"] == "codex" and len(catalog["models"]) == 6,
          str(catalog)[:200])
    unknown = fd.result(
        "providers.accounts.catalog",
        {"provider": {"kind": "", "instance": ""}})
    check("catalog for a blank kind is an empty status",
          unknown["kind"] == "" and unknown["models"] == [],
          str(unknown)[:200])
    listed = fd.result("threads.list", {}, "sidebar")
    check("threads.list honors the sidebar profile",
          all("fixture" not in t["title"]
              for t in listed["threads"]),
          str([t["title"] for t in listed["threads"]]))
    got = fd.result("threads.get", {"thread_id": fd.tid(13)}, "full")
    check("threads.get serves the transcript fixture",
          len(got["transcript"]) == 15
          and got["thread"]["title"] == "Transcript parity fixture",
          str(got)[:200])


def ws_rpc(sock, buf, req_id, method, params):
    payload = json.dumps({"jsonrpc": "2.0", "id": req_id,
                          "method": method,
                          "params": params}).encode("utf-8")
    mask = b"\x01\x02\x03\x04"
    head = bytes([0x81, 0x80 | len(payload)]) if len(payload) < 126 \
        else bytes([0x81, 0x80 | 126]) + struct.pack(">H",
                                                     len(payload))
    sock.sendall(head + mask + bytes(
        b ^ mask[i % 4] for i, b in enumerate(payload)))
    while len(buf) < 2:
        buf += sock.recv(65536)
    length = buf[1] & 0x7F
    offset = 2
    if length == 126:
        while len(buf) < 4:
            buf += sock.recv(65536)
        length = struct.unpack(">H", buf[2:4])[0]
        offset = 4
    while len(buf) < offset + length:
        buf += sock.recv(65536)
    reply = json.loads(buf[offset:offset + length].decode("utf-8"))
    return reply, buf[offset + length:]


def argv_checks():
    # A mistyped profile in argv[3] used to be ignored and the
    # default seed served; a non-numeric port tracebacked;
    # port 0 bound ephemeral while the log claimed 127.0.0.1:0.
    for argv, name in [
            (["44173", "full", "extra"], "extra arg exits 2"),
            (["abc"], "non-numeric port exits 2"),
            (["0"], "port 0 exits 2"),
            (["65536"], "oversized port exits 2"),
            (["+44173"], "signed port exits 2"),
            (["nope"], "unknown profile exits 2")]:
        bad = subprocess.run([sys.executable, FAKE] + argv,
                             capture_output=True, text=True, timeout=10)
        check(name, bad.returncode == 2
              and "Traceback" not in bad.stderr,
              bad.stdout + bad.stderr)


def raw_frame(payload, opcode=0x1, masked=True, fin=True):
    mask = b"\x01\x02\x03\x04"
    head = bytes([(0x80 if fin else 0) | opcode])
    flag = 0x80 if masked else 0
    if len(payload) < 126:
        head += bytes([flag | len(payload)])
    else:
        head += bytes([flag | 126]) + struct.pack(">H", len(payload))
    if not masked:
        return head + payload
    return head + mask + bytes(b ^ mask[i % 4]
                               for i, b in enumerate(payload))


def read_frame(sock, buf):
    while len(buf) < 2:
        chunk = sock.recv(65536)
        if not chunk:
            return None, buf
        buf += chunk
    length = buf[1] & 0x7F
    offset = 2
    if length == 126:
        while len(buf) < 4:
            buf += sock.recv(65536)
        length = struct.unpack(">H", buf[2:4])[0]
        offset = 4
    while len(buf) < offset + length:
        chunk = sock.recv(65536)
        if not chunk:
            return None, buf
        buf += chunk
    return (buf[0] & 0x0F, buf[offset:offset + length]), \
        buf[offset + length:]


def upgrade(sock, port, extra=b""):
    key = base64.b64encode(b"0123456789abcdef").decode("ascii")
    sock.sendall(
        ("GET /ws HTTP/1.1\r\nhost: x\r\nupgrade: websocket\r\n"
         "connection: Upgrade\r\nsec-websocket-key: %s\r\n"
         "sec-websocket-version: 13\r\n" % key).encode("ascii")
        + extra + b"\r\n")
    reply = b""
    while b"\r\n\r\n" not in reply:
        reply += sock.recv(65536)
    head, _, buf = reply.partition(b"\r\n\r\n")
    return head, buf


def wire_checks():
    argv_checks()

    probe = socket.socket()
    probe.bind(("127.0.0.1", 0))
    port = probe.getsockname()[1]
    probe.close()
    proc = subprocess.Popen(
        [sys.executable, FAKE, str(port), "composer"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        deadline = time.time() + 10
        sock = None
        while time.time() < deadline:
            try:
                sock = socket.create_connection(("127.0.0.1", port), 1)
                break
            except OSError:
                time.sleep(0.1)
        check("server listens", sock is not None)
        if sock is None:
            return
        sock.sendall(b"POST /session HTTP/1.1\r\nhost: x\r\n"
                     b"content-length: 0\r\n\r\n")
        reply = b""
        while b"\r\n\r\n" not in reply or b"ticket" not in reply:
            reply += sock.recv(65536)
        check("session POST returns a ticket", b'"ticket"' in reply,
              reply.decode("latin-1"))
        sock.close()

        sock = socket.create_connection(("127.0.0.1", port), 2)
        key = base64.b64encode(b"0123456789abcdef").decode("ascii")
        sock.sendall(
            ("GET /ws HTTP/1.1\r\nhost: x\r\nupgrade: websocket\r\n"
             "connection: Upgrade\r\nsec-websocket-key: %s\r\n"
             "sec-websocket-version: 13\r\n\r\n" % key).encode("ascii"))
        reply = b""
        while b"\r\n\r\n" not in reply:
            reply += sock.recv(65536)
        head, _, buf = reply.partition(b"\r\n\r\n")
        check("websocket upgrade accepted",
              b"101" in head.splitlines()[0], head.decode("latin-1"))
        rpc, buf = ws_rpc(sock, buf, 1, "threads.list", {})
        titles = alpha_titles("composer")
        got = sidebar_order(
            [t for t in rpc["result"]["threads"]
             if t["project_id"] == "alpha"])
        check("wire threads.list serves the composer profile",
              rpc["id"] == 1 and got == titles, str(got))
        rpc, buf = ws_rpc(
            sock, buf, 2, "providers.accounts.catalog",
            {"provider": {"kind": "claude-code",
                          "instance": "default"}})
        check("wire catalog serves claude models",
              [m["display_name"] for m in rpc["result"]["models"]]
              == ["Sonnet", "Opus"], str(rpc)[:200])
        # Malformed RPC answers with a JSON-RPC error and the
        # connection stays usable; it used to drop silently
        # (invalid JSON) or kill the handler thread with a
        # traceback (non-object request, list params).
        for payload, code, name in [
                (b"not json", -32700, "invalid JSON is a parse error"),
                (b'{"id":9,"id":10,"method":"threads.list"}',
                 -32700, "duplicate keys are a parse error"),
                (b"[1,2]", -32600, "non-object request rejected"),
                (b'{"id":9,"method":"threads.list","params":[]}',
                 -32600, "list params rejected"),
                (b'{"id":9,"method":7}', -32600,
                 "non-string method rejected")]:
            sock.sendall(raw_frame(payload))
            frame, buf = read_frame(sock, buf)
            reply = json.loads(frame[1].decode("utf-8")) \
                if frame else {}
            check(name, frame is not None and frame[0] == 0x1
                  and reply.get("error", {}).get("code") == code,
                  str(frame))
        rpc, buf = ws_rpc(sock, buf, 3, "threads.list", {})
        check("connection survives RPC errors", rpc["id"] == 3,
              str(rpc)[:200])
        sock.close()

        # Only POST /session and a well-formed upgrade are
        # served; everything else used to get the ticket.
        for request, want, name in [
                (b"GET /wrong HTTP/1.1\r\nhost: x\r\n\r\n",
                 b"404", "wrong path is not a session"),
                (b"GET /session HTTP/1.1\r\nhost: x\r\n\r\n",
                 b"404", "GET /session is not a session"),
                (b"POST /session HTTP/1.1\r\nhost: x\r\nhost: y\r\n"
                 b"content-length: 0\r\n\r\n",
                 b"400", "duplicate header rejected"),
                (b"GET /ws HTTP/1.1\r\nhost: x\r\n"
                 b"upgrade: websocket\r\nconnection: Upgrade\r\n"
                 b"sec-websocket-version: 13\r\n\r\n",
                 b"400", "upgrade without key rejected"),
                (b"GET /ws HTTP/1.1\r\nhost: x\r\n"
                 b"upgrade: websocket\r\nconnection: Upgrade\r\n"
                 b"sec-websocket-key: aGVsbG8=\r\n"
                 b"sec-websocket-version: 13\r\n\r\n",
                 b"400", "upgrade with short key rejected")]:
            sock = socket.create_connection(("127.0.0.1", port), 2)
            sock.sendall(request)
            reply = sock.recv(65536)
            check(name, want in reply.splitlines()[0],
                  reply.decode("latin-1"))
            sock.close()

        # Unmasked client frames and stray continuations are
        # protocol errors (close 1002), not answered RPC.
        for payload, opcode, masked, name in [
                (json.dumps({"id": 1, "method": "threads.list"})
                 .encode("utf-8"), 0x1, False,
                 "unmasked frame closes 1002"),
                (b"orphan", 0x0, True,
                 "stray continuation closes 1002")]:
            sock = socket.create_connection(("127.0.0.1", port), 2)
            head, buf = upgrade(sock, port)
            sock.sendall(raw_frame(payload, opcode, masked))
            frame, buf = read_frame(sock, buf)
            check(name, frame is not None and frame[0] == 0x8
                  and frame[1] == struct.pack(">H", 1002),
                  str(frame))
            sock.close()
    finally:
        proc.terminate()
        try:
            out, _ = proc.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            out, _ = proc.communicate()
    check("startup log names the profile",
          "profile=composer" in out, out)
    check("rpc log records the calls",
          "rpc threads.list" in out
          and "rpc providers.accounts.catalog" in out, out)


def composer_state_checks():
    # The M4 references carry stored client defaults (Codex /
    # GPT-6.1-Sol / Low); the capture harness seeds the same
    # composer.json so the picker renders that state. The
    # seeded model must exist in the fakedaemon Codex catalog
    # at the seeded effort, or the chip would fall back.
    spec = importlib.util.spec_from_file_location(
        "seed_composer_state",
        os.path.join(HERE, "seed_composer_state.py"))
    seed = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(seed)
    with tempfile.TemporaryDirectory() as data_dir:
        path = seed.seed(data_dir)
        check("composer state lands at data/composer.json",
              path == os.path.join(data_dir, "data",
                                   "composer.json"), path)
        with open(path, encoding="utf-8") as fh:
            state = json.load(fh)
    target = state["draftTarget"]
    check("seeded draft target is Codex/GPT-6.1-Sol/Low",
          target == {"kind": "codex", "instance": "default",
                     "model": "gpt-6.1-sol", "effort": "low",
                     "mode": "supervised"}, str(target))
    codex = fd.provider_status("codex")
    model = next((m for m in codex["models"]
                  if m["id"] == target["model"]), None)
    check("seeded model/effort exist in the Codex catalog",
          model is not None
          and target["effort"] in model["efforts"], str(model))
    check("seeded favorites/recents start empty",
          state["favorites"] == [] and state["recents"] == [],
          str(state))


def main():
    seed_checks()
    composer_state_checks()
    wire_checks()
    print("test_fakedaemon: %d passed, %d failed"
          % (pass_count, fail_count))
    return 0 if fail_count == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
