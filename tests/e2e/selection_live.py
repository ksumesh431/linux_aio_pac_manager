#!/usr/bin/env python3
"""Native S21 controlled live F07 origins selection journey.

Starts two loopback HTTPS origins with a test-only CA injected through
SSL_CERT_FILE into the isolated desktop process, seeds the reviewed portable
pair, drives the default Install button and manual pinned offer through review,
receipt, removal, network reversal, source toggle and keyboard activation.
"""

import base64
import json
import os
import shutil
import signal
import socket
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests" / "fixtures" / "network"))
import seed_selection  # noqa: E402

APP = os.environ.get("AIO_DESKTOP_BIN", str(ROOT / "target" / "release" / "desktop"))
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER")
ARTIFACTS = ROOT / "target" / "e2e" / "s21"
CERT = ROOT / "tests" / "fixtures" / "network" / "ca.pem"
SERVER_CERT = ROOT / "tests" / "fixtures" / "network" / "server.pem"
SERVER_KEY = ROOT / "tests" / "fixtures" / "network" / "server.key"
ARTIFACT_SIZE = (ROOT / "tests" / "fixtures" / "network" / "clock.tar.gz").stat().st_size
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "120"))
ORIGIN_A = "a" * 32
ORIGIN_B = "b" * 32


class OriginState:
    def __init__(self, name: str, port: int):
        self.name = name
        self.port = port
        self.lock = threading.Lock()
        self.latency_ms = 20
        self.bytes_per_sec = 512 * 1024
        self.ignore_range = False
        self.captive = False
        self.outage = False
        self.requests = 0
        self.probe_requests = 0
        self.full_requests = 0
        self.bytes_sent = 0

    def configure(self, **values):
        with self.lock:
            for key, value in values.items():
                setattr(self, key, value)

    def snapshot(self):
        with self.lock:
            return {
                "requests": self.requests,
                "probe_requests": self.probe_requests,
                "full_requests": self.full_requests,
                "bytes_sent": self.bytes_sent,
            }


class OriginServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, address, handler, state: OriginState, artifact: bytes):
        super().__init__(address, handler)
        self.origin_state = state
        self.artifact = artifact

    def handle_error(self, request, client_address):
        pass


class OriginHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        pass

    def do_GET(self):
        state = self.server.origin_state
        with state.lock:
            state.requests += 1
            outage = state.outage
            captive = state.captive
            latency_ms = state.latency_ms
            bytes_per_sec = state.bytes_per_sec
            ignore_range = state.ignore_range
        if outage:
            self.close_connection = True
            try:
                self.connection.close()
            except OSError:
                pass
            return
        if self.path.split("?", 1)[0] != "/portable/clock.tar.gz":
            self.send_error(404)
            return
        if captive:
            body = b"<!DOCTYPE html><html><body>captive portal</body></html>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)
            self.close_connection = True
            return
        range_header = self.headers.get("range")
        use_range = bool(range_header) and not ignore_range
        if range_header:
            with state.lock:
                state.probe_requests += 1
        else:
            with state.lock:
                state.full_requests += 1
        if use_range:
            body = self.server.artifact[:65536]
            status = 206
        else:
            body = self.server.artifact
            status = 200
        if latency_ms > 0:
            time.sleep(latency_ms / 1000.0)
        self.send_response(status)
        self.send_header("Content-Type", "application/gzip")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        if status == 206:
            self.send_header("Content-Range", f"bytes 0-{len(body) - 1}/{ARTIFACT_SIZE}")
        self.end_headers()
        self.close_connection = True
        view = memoryview(body)
        offset = 0
        try:
            while offset < len(view):
                chunk = view[offset : offset + 8192]
                self.wfile.write(chunk)
                self.wfile.flush()
                with state.lock:
                    state.bytes_sent += len(chunk)
                offset += len(chunk)
                if bytes_per_sec > 0:
                    time.sleep(len(chunk) / bytes_per_sec)
        except (BrokenPipeError, ConnectionResetError, OSError):
            pass


def start_origin(state: OriginState, artifact: bytes) -> OriginServer:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(str(SERVER_CERT), str(SERVER_KEY))
    server = OriginServer(("127.0.0.1", state.port), OriginHandler, state, artifact)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(port, method, path, body=None, timeout=60):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as response:
        return json.loads(response.read())


def wait_for(port, deadline):
    while time.time() < deadline:
        try:
            request(port, "GET", "/status", timeout=2)
            return
        except (urllib.error.URLError, OSError):
            time.sleep(0.1)
    raise RuntimeError("tauri-driver did not start")


def execute(port, session, script, args=None, timeout=30):
    result = request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": script, "args": args or []},
        timeout=timeout,
    )
    value = result.get("value")
    if isinstance(value, dict) and value.get("error"):
        raise RuntimeError(value["error"])
    return value


def body_text(port, session):
    return execute(port, session, "return document.body ? document.body.innerText : '';") or ""


def wait_for_text(port, session, expected, timeout=TIMEOUT):
    end = time.time() + timeout
    last = ""
    while time.time() < end:
        try:
            last = body_text(port, session)
            if expected in last:
                return last
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.15)
    raise RuntimeError(f"body never contained {expected!r}: {last[:600]}")


def wait_for_absent_text(port, session, expected, timeout=TIMEOUT):
    end = time.time() + timeout
    last = ""
    while time.time() < end:
        last = body_text(port, session)
        if expected not in last:
            return
        time.sleep(0.15)
    raise RuntimeError(f"body still contained {expected!r}")


def wait_for_reloaded_text(port, session, expected, timeout=180):
    time.sleep(0.8)
    end = time.time() + timeout
    last = ""
    while time.time() < end:
        try:
            execute(port, session, "location.reload(); return true;")
            time.sleep(0.3)
            last = body_text(port, session)
            if expected in last:
                return last
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.4)
    raise RuntimeError(f"body never contained {expected!r} after reload: {last[:600]}")


def click_text(port, session, text, timeout=30, exact=False):
    end = time.time() + timeout
    while time.time() < end:
        try:
            execute(
                port,
                session,
                """
                const target = Array.from(document.querySelectorAll('button, a, summary')).find(
                    (element) => arguments[1]
                        ? element.textContent.trim() === arguments[0]
                        : (element.textContent.trim() === arguments[0]
                            || element.textContent.trim().startsWith(arguments[0]))
                );
                if (!target) throw new Error('missing control: ' + arguments[0]);
                target.click();
                """,
                [text, exact],
            )
            return
        except (urllib.error.HTTPError, RuntimeError):
            time.sleep(0.2)
    raise RuntimeError(f"control not found: {text}")


def press_enter(port, session):
    request(
        port,
        "POST",
        f"/session/{session}/actions",
        {
            "actions": [
                {
                    "type": "key",
                    "id": "keyboard",
                    "actions": [
                        {"type": "keyDown", "value": "\ue007"},
                        {"type": "keyUp", "value": "\ue007"},
                    ],
                }
            ]
        },
        timeout=10,
    )


def note(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=60)["value"]
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    path = ARTIFACTS / name
    path.write_bytes(base64.b64decode(shot))
    print(f"screenshot: {path}")


def start_driver(root, ca_path):
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=str(Path(root) / "data"),
        XDG_CACHE_HOME=str(Path(root) / "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
        SSL_CERT_FILE=str(ca_path),
    )
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        raise RuntimeError("tauri-driver or WebKitWebDriver not found")
    process = subprocess.Popen(
        [driver, "--port", str(port), "--native-driver", native],
        env=env,
        start_new_session=True,
    )
    session = None
    try:
        wait_for(port, time.time() + 30)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]
        wait_for_text(port, session, "Applications")
        return process, port, session
    except Exception:
        stop_driver(process, port, session)
        raise


def stop_driver(process, port, session):
    if session:
        try:
            request(port, "DELETE", f"/session/{session}", timeout=10)
        except Exception:
            pass
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait(timeout=5)
    time.sleep(0.5)


def db_scalar(database, query, params=()):
    connection = sqlite3.connect(database, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        return connection.execute(query, params).fetchone()
    finally:
        connection.close()


def latest_operation(database):
    row = db_scalar(
        database,
        "SELECT public_key, state, error_code, plan_json, installation_key FROM operations ORDER BY id DESC LIMIT 1",
    )
    if not row:
        return None
    key, state, error_code, plan_json, installation_key = row
    plan = json.loads(plan_json) if plan_json else None
    return {
        "key": key,
        "state": state,
        "errorCode": error_code,
        "plan": plan,
        "installationKey": installation_key,
    }


def wait_operation_state(database, state, timeout=120):
    end = time.time() + timeout
    last = None
    while time.time() < end:
        last = latest_operation(database)
        if last and last["state"] == state:
            return last
        time.sleep(0.25)
    raise RuntimeError(f"operation never reached {state}: {last}")


def operation_count(database) -> int:
    return db_scalar(database, "SELECT COUNT(*) FROM operations")[0]


def click_default_install_expect_review(port, session, database, label):
    click_wall = time.time()
    click_text(port, session, "Install", exact=True)
    wait_for_text(port, session, "Comparing available sources…", timeout=5)
    wait_for_text(port, session, "Cancel operation", timeout=120)
    end = time.time() + 180
    last = ""
    while time.time() < end:
        last = body_text(port, session)
        if "Source selection" in last:
            break
        execute(port, session, "location.reload(); return true;")
        time.sleep(0.15)
    else:
        raise RuntimeError(f"review never showed source selection: {last[:500]}")
    review_wall = time.time() - click_wall
    wait_for_text(port, session, "Review the plan")
    operation = wait_operation_state(database, "awaiting_review", timeout=30)
    return operation, review_wall


def main() -> int:
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    artifact = (ROOT / "tests" / "fixtures" / "network" / "clock.tar.gz").read_bytes()
    origin_a = OriginState("A", 18443)
    origin_b = OriginState("B", 18444)
    servers = [start_origin(origin_a, artifact), start_origin(origin_b, artifact)]
    root = tempfile.mkdtemp(prefix="aio-s21-")
    database = Path(root) / "data" / "com.kp.aiopacmanager" / "aio-pac-manager.sqlite"
    process = port = session = None
    try:
        process, port, session = start_driver(root, CERT)
        stop_driver(process, port, session)
        process = port = session = None
        seed_selection.seed(database)
        print("SEEDED selection pair")
        process, port, session = start_driver(root, CERT)
        wait_for_text(port, session, "Clock", timeout=120)
        wait_for_text(port, session, "auto eligible")
        assert execute(
            port,
            session,
            "return Boolean(Array.from(document.querySelectorAll('form[action=\"/install-plans\"] input[name=\"policy\"][value=\"auto\"]')).length);",
        ), "default Install form missing"
        note(port, session, "selection-discover.png")

        # Outage: both origins unreachable -> connection required, no operation.
        origin_a.configure(outage=True)
        origin_b.configure(outage=True)
        before = operation_count(database)
        click_text(port, session, "Install", exact=True)
        wait_for_text(port, session, "Connection required: no verified source is reachable.", timeout=60)
        assert operation_count(database) == before, "outage created an operation"
        screenshot_outage = body_text(port, session)
        assert "Connection required" in screenshot_outage
        origin_a.configure(outage=False)
        origin_b.configure(outage=False)

        # Captive portal on A with B reachable -> no reliable comparison.
        origin_a.configure(captive=True, latency_ms=10, bytes_per_sec=512 * 1024)
        origin_b.configure(captive=False, latency_ms=300, bytes_per_sec=128 * 1024)
        click_text(port, session, "Install", exact=True)
        wait_for_text(port, session, "No reliable comparison—choose a source.", timeout=60)
        assert operation_count(database) == before, "captive comparison created an operation"
        origin_a.configure(captive=False)

        # A fast (and ignoring Range) beats B slow; cancel the review.
        origin_a.configure(
            latency_ms=20, bytes_per_sec=512 * 1024, ignore_range=True, captive=False
        )
        origin_b.configure(
            latency_ms=420, bytes_per_sec=128 * 1024, ignore_range=False, captive=False
        )
        stats_a_before = origin_a.snapshot()
        stats_b_before = origin_b.snapshot()
        operation, wall_a = click_default_install_expect_review(port, session, database, "A")
        wait_for_text(port, session, "Origin A")
        wait_for_text(port, session, "Lowest estimated download time.")
        note(port, session, "selection-review-a.png")
        evidence = operation["plan"]["selection"]
        assert evidence["chosenSourceKey"] == ORIGIN_A, evidence
        assert evidence["chosenSourceLabel"] == "Origin A"
        assert evidence["reasonCode"] == "lowest_estimated_download_time"
        assert evidence["comparison"] == "full_transfer"
        assert 0 < evidence["probeBytes"] <= 2 * 65536, evidence
        stats_a_mid = origin_a.snapshot()
        stats_b_mid = origin_b.snapshot()
        assert stats_a_mid["probe_requests"] > stats_a_before["probe_requests"]
        assert stats_b_mid["probe_requests"] > stats_b_before["probe_requests"]
        assert stats_a_mid["full_requests"] == stats_a_before["full_requests"] + 1
        assert stats_b_mid["full_requests"] == stats_b_before["full_requests"]
        print(
            f"SCENARIO_A chosen=Origin A wall_s={wall_a:.2f} probe_bytes={evidence['probeBytes']} "
            f"originA={stats_a_mid} originB={stats_b_mid}"
        )
        click_text(port, session, "Cancel operation")
        wait_for_text(port, session, "cancelled", timeout=60)
        execute(port, session, "location.href = '/'; return true;")
        wait_for_text(port, session, "Clock", timeout=120)
        wait_for_text(port, session, "Show 2 sources")

        # Reverse network conditions: B must win on fresh probes.
        origin_a.configure(
            latency_ms=420, bytes_per_sec=128 * 1024, ignore_range=False, captive=False
        )
        origin_b.configure(
            latency_ms=20, bytes_per_sec=512 * 1024, ignore_range=False, captive=False
        )
        stats_a_rev_before = origin_a.snapshot()
        stats_b_rev_before = origin_b.snapshot()
        operation, wall_b = click_default_install_expect_review(port, session, database, "B")
        wait_for_text(port, session, "Origin B")
        wait_for_text(port, session, "Lowest estimated download time.")
        note(port, session, "selection-review-b.png")
        evidence = operation["plan"]["selection"]
        assert evidence["chosenSourceKey"] == ORIGIN_B, evidence
        assert evidence["chosenSourceLabel"] == "Origin B"
        assert evidence["measuredOriginCount"] == 2
        assert evidence["usedRecentMeasurements"] is False
        stats_a_rev_after = origin_a.snapshot()
        stats_b_rev_after = origin_b.snapshot()
        assert stats_a_rev_after["probe_requests"] > stats_a_rev_before["probe_requests"]
        assert stats_b_rev_after["probe_requests"] > stats_b_rev_before["probe_requests"]
        print(
            f"SCENARIO_B chosen=Origin B wall_s={wall_b:.2f} probe_bytes={evidence['probeBytes']} "
            f"originA={stats_a_rev_after} originB={stats_b_rev_after}"
        )

        # Complete the winner and verify receipt, provider files and removal.
        click_text(port, session, "Install", exact=True)
        wait_for_reloaded_text(port, session, "is ready in the library", timeout=180)
        note(port, session, "selection-installed.png")
        installed = db_scalar(
            database,
            "SELECT public_key, source_key, source_revision, provider, version, state "
            "FROM installations ORDER BY id DESC LIMIT 1",
        )
        assert installed is not None, "no installation row"
        install_key, source_key, source_revision, provider, version, state = installed
        assert source_key == ORIGIN_B, installed
        assert source_revision == 1 and provider == "tar" and version == "unknown", installed
        assert state == "installed", installed
        operation_install_key = (latest_operation(database) or {}).get("installationKey")
        if operation_install_key and operation_install_key != install_key:
            raise AssertionError(f"operation installation key mismatch: {operation_install_key} != {install_key}")
        app_dir = Path(root) / "data" / "com.kp.aiopacmanager" / "apps" / install_key
        manifest = json.loads((app_dir / "manifest.json").read_text())
        assert manifest["installationKey"] == install_key
        assert manifest["origin"]["sourceKey"] == ORIGIN_B, manifest["origin"]
        assert (app_dir / "payload" / "AppRun").is_file()
        print(f"RECEIPT_OK install={install_key} source=Origin B provider=tar version={version}")

        execute(port, session, "location.href = '/installed'; return true;")
        wait_for_text(port, session, "Clock", timeout=60)
        click_text(port, session, "Remove…")
        wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
        click_text(port, session, "Remove", exact=True)
        wait_for_reloaded_text(port, session, "Removed", timeout=180)
        note(port, session, "selection-removed.png")
        assert not app_dir.exists(), "managed app directory remained after removal"
        remaining = db_scalar(database, "SELECT COUNT(*) FROM installations WHERE state != 'removed'")[0]
        assert remaining == 0, f"active install remained: {remaining}"

        # Manual override: exact slower B while A is faster. No probes occur.
        origin_a.configure(latency_ms=20, bytes_per_sec=512 * 1024, ignore_range=False, captive=False)
        origin_b.configure(latency_ms=420, bytes_per_sec=128 * 1024, ignore_range=False, captive=False)
        execute(port, session, "location.href = '/'; return true;")
        wait_for_text(port, session, "Clock", timeout=120)
        wait_for_text(port, session, "Show 2 sources")
        click_text(port, session, "Show 2 sources")
        wait_for_text(port, session, "Install from Origin B")
        stats_a_manual_before = origin_a.snapshot()
        stats_b_manual_before = origin_b.snapshot()
        click_text(port, session, "Install from Origin B")
        wait_for_text(port, session, "Cancel operation", timeout=120)
        end = time.time() + 120
        last = ""
        while time.time() < end:
            last = body_text(port, session)
            if "Review the plan" in last:
                break
            execute(port, session, "location.reload(); return true;")
            time.sleep(0.15)
        else:
            raise RuntimeError(f"manual review never appeared: {last[:500]}")
        note(port, session, "selection-manual-review.png")
        manual_op = wait_operation_state(database, "awaiting_review", timeout=30)
        assert manual_op["plan"].get("selection") is None, "manual exact plan carried auto selection"
        assert manual_op["plan"]["tar"]["sourceKey"] == ORIGIN_B
        stats_a_manual = origin_a.snapshot()
        stats_b_manual = origin_b.snapshot()
        assert stats_a_manual["probe_requests"] == stats_a_manual_before["probe_requests"]
        assert stats_b_manual["probe_requests"] == stats_b_manual_before["probe_requests"]
        assert stats_b_manual["full_requests"] > stats_b_manual_before["full_requests"]
        print(
            f"MANUAL_EXACT pinned=Origin B probes_unchanged=true "
            f"originA={stats_a_manual} originB={stats_b_manual}"
        )
        click_text(port, session, "Install", exact=True)
        wait_for_reloaded_text(port, session, "is ready in the library", timeout=180)
        manual_installed = db_scalar(
            database,
            "SELECT source_key, state FROM installations ORDER BY id DESC LIMIT 1",
        )
        assert manual_installed == (ORIGIN_B, "installed"), manual_installed
        execute(port, session, "location.href = '/installed'; return true;")
        wait_for_text(port, session, "Clock", timeout=60)
        click_text(port, session, "Remove…")
        wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
        click_text(port, session, "Remove", exact=True)
        wait_for_reloaded_text(port, session, "Removed", timeout=180)
        note(port, session, "selection-manual-removed.png")

        # Source toggle still works, then activate the default Install button by keyboard.
        execute(port, session, "location.href = '/'; return true;")
        wait_for_text(port, session, "Clock", timeout=120)
        click_text(port, session, "Origin A · 1")
        wait_for_text(port, session, "1 source", timeout=60)
        note(port, session, "selection-source-filter.png")
        click_text(port, session, "All sources")
        wait_for_text(port, session, "2 sources", timeout=60)
        origin_a.configure(latency_ms=20, bytes_per_sec=512 * 1024)
        origin_b.configure(latency_ms=120, bytes_per_sec=256 * 1024)
        execute(
            port,
            session,
            "const button = document.querySelector('form[action=\"/install-plans\"] button[type=submit]'); "
            "button.focus(); return document.activeElement === button;",
        )
        press_enter(port, session)
        wait_for_text(port, session, "Cancel operation", timeout=120)
        end = time.time() + 120
        last = ""
        while time.time() < end:
            last = body_text(port, session)
            if "Source selection" in last:
                break
            execute(port, session, "location.reload(); return true;")
            time.sleep(0.15)
        else:
            raise RuntimeError(f"keyboard review never appeared: {last[:500]}")
        keyboard_op = wait_operation_state(database, "awaiting_review", timeout=30)
        assert keyboard_op["plan"]["selection"]["chosenSourceKey"] == ORIGIN_A
        note(port, session, "selection-keyboard-review.png")
        click_text(port, session, "Cancel operation")
        wait_for_text(port, session, "cancelled", timeout=60)
        print(
            f"SOURCE_TOGGLE_AND_KEYBOARD_OK originA={origin_a.snapshot()} originB={origin_b.snapshot()}"
        )
        print("SELECTION_LIVE_PASS")
        return 0
    finally:
        for server in servers:
            server.shutdown()
            server.server_close()
        if process is not None:
            stop_driver(process, port, session)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SELECTION_LIVE_FAIL: {error}", file=sys.stderr, flush=True)
        raise
