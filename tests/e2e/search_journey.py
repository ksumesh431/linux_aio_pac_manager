#!/usr/bin/env python3
"""Native S20 search, ranking, keyboard, IME, stale-response and revision journey.

Seeds the reproducible 100,000-offer / 50,000-group F06 fixture into an isolated
manager database after the first launch creates the schema, then drives the
native WebKitGTK window through typed ranking queries and failure states.
"""

import base64
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests" / "fixtures" / "search"))
import seed as search_seed  # noqa: E402

APP = os.environ.get("AIO_DESKTOP_BIN", str(ROOT / "target" / "debug" / "desktop"))
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER")
ARTIFACTS = ROOT / "target" / "e2e" / "s20"
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "120"))
SOURCE_B = "b" * 32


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
        time.sleep(0.3)
    raise RuntimeError(f"body never contained {expected!r}: {last[:500]}")


def results_state(port, session):
    return execute(
        port,
        session,
        """
        const section = document.querySelector('[data-catalog-results]');
        if (!section) return {present: false};
        return {
            present: true,
            query: section.getAttribute('data-filter-query') || '',
            sourceKey: section.getAttribute('data-source-key') || '',
            pageNumber: Number(section.getAttribute('data-page-number') || '1'),
            searching: section.getAttribute('data-searching'),
            total: Number(section.getAttribute('data-result-count') || '0'),
            names: Array.from(document.querySelectorAll('[data-catalog-group]')).map(
                (node) => node.getAttribute('data-app-name') || ''
            ),
            text: section.innerText,
        };
        """,
    )


def wait_results(port, session, query, timeout=TIMEOUT, condition=None, source_key=None, page_number=None):
    end = time.time() + timeout
    last = None
    while time.time() < end:
        try:
            last = results_state(port, session)
            if (
                last.get("present")
                and last.get("query") == query
                and (source_key is None or last.get("sourceKey") == source_key)
                and (page_number is None or last.get("pageNumber") == page_number)
                and last.get("searching") == "false"
                and (condition is None or condition(last))
            ):
                return last
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.15)
    raise RuntimeError(f"results for {query!r} never settled: {last}")


def set_input(port, session, value, dispatch=True):
    execute(
        port,
        session,
        """
        const element = document.querySelector('#catalog-search');
        if (!element) throw new Error('missing search input');
        const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
        setter.call(element, arguments[0]);
        if (arguments[1]) {
            element.dispatchEvent(new Event('input', { bubbles: true }));
            element.dispatchEvent(new Event('change', { bubbles: true }));
        }
        return element.value;
        """,
        [value, dispatch],
    )


def search(port, session, query, timeout=TIMEOUT):
    set_input(port, session, query)
    return wait_results(port, session, query.strip(), timeout=timeout)


def click_text(port, session, text, timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        try:
            execute(
                port,
                session,
                """
                const target = Array.from(document.querySelectorAll('button, a, summary')).find(
                    (element) => element.textContent.trim() === arguments[0]
                        || element.textContent.trim().startsWith(arguments[0])
                );
                if (!target) throw new Error('missing control: ' + arguments[0]);
                target.click();
                """,
                [text],
            )
            return
        except (urllib.error.HTTPError, RuntimeError):
            time.sleep(0.25)
    raise RuntimeError(f"control not found: {text}")


def note(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=60)["value"]
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    path = ARTIFACTS / name
    path.write_bytes(base64.b64decode(shot))
    print(f"screenshot: {path}")


def start_driver(root):
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=str(Path(root) / "data"),
        XDG_CACHE_HOME=str(Path(root) / "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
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


def main() -> int:
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s20-journey-")
    database = Path(root) / "data" / "com.kp.aiopacmanager" / "aio-pac-manager.sqlite"
    process = port = session = None
    try:
        process, port, session = start_driver(root)
        stop_driver(process, port, session)
        process = port = session = None

        fixture = search_seed.seed(database, groups=50_000)
        print(f"SEEDED groups={fixture['groups']} offers={fixture['offers']}")
        process, port, session = start_driver(root)
        home = wait_results(
            port,
            session,
            "",
            timeout=180,
            condition=lambda state: state["total"] == 50_000 and len(state["names"]) == 30,
        )
        print("HOME", home["total"], home["names"][0], home["names"][-1])
        note(port, session, "search-home.png")

        icons = execute(
            port,
            session,
            """
            const rows = document.querySelectorAll('[data-catalog-group]');
            return {
                rows: rows.length,
                fallbacks: document.querySelectorAll('[data-icon-fallback]').length,
                images: document.querySelectorAll('[data-app-icon="image"]').length,
            };
            """,
        )
        print(f"ICON_FALLBACK={icons['fallbacks']}/{icons['rows']} images={icons['images']}")
        if icons["rows"] != 30 or icons["fallbacks"] != 30 or icons["images"] != 0:
            raise AssertionError(f"unexpected icon fallback counts: {icons}")

        clock = search(port, session, " CLOCK ")
        expected_order = ["Clock", "Alarm Clock"]
        if clock["names"][:2] != expected_order:
            raise AssertionError(f"CLOCK order mismatch: {clock['names'][:5]}")
        if "Clockwork" not in clock["names"] or "Cloud" in clock["names"]:
            raise AssertionError(f"CLOCK result set mismatch: {clock['names']}")
        if not (clock["names"].index("Alarm Clock") < clock["names"].index("Clockwork")):
            raise AssertionError("word match did not outrank prefix match")
        note(port, session, "search-clock.png")

        typo = search(port, session, "clcok")
        if "Clock" not in typo["names"] or "Cloud" in typo["names"]:
            raise AssertionError(f"clcok mismatch: {typo['names']}")
        note(port, session, "search-typo.png")

        one_edit = search(port, session, "clok")
        if "Clock" not in one_edit["names"] or "Clocks" not in one_edit["names"]:
            raise AssertionError(f"clok mismatch: {one_edit['names']}")
        if one_edit["names"].index("Clock") > one_edit["names"].index("Clocks"):
            raise AssertionError(f"one edit did not outrank subsequence: {one_edit['names']}")

        gmp = search(port, session, "gmp")
        if "GIMP" not in gmp["names"] or "Map" in gmp["names"]:
            raise AssertionError(f"gmp mismatch: {gmp['names']}")

        short_query = search(port, session, "gp")
        if short_query["total"] != 0:
            raise AssertionError(f"short query invoked fuzzy matching: {short_query['names']}")

        cpp = search(port, session, "c++")
        if cpp["names"] != ["C++", "C++ Tools"]:
            raise AssertionError(f"c++ mismatch: {cpp['names']}")

        cafe = search(port, session, "cafe\u0301")
        if cafe["names"][:2] != ["Café", "Cafe"]:
            raise AssertionError(f"cafe mismatch: {cafe['names']}")

        multi = search(port, session, "paint qt")
        if multi["names"] != ["Qt Paint"]:
            raise AssertionError(f"paint qt mismatch: {multi['names']}")
        note(port, session, "search-multitoken.png")

        alias = search(port, session, "gedit")
        if alias["names"] != ["Text Editor"]:
            raise AssertionError(f"alias mismatch: {alias['names']}")
        identifier = search(port, session, "org.gnome.gedit")
        if identifier["names"] != ["Text Editor"]:
            raise AssertionError(f"id mismatch: {identifier['names']}")

        non_latin = search(port, session, "приложение часы")
        if non_latin["names"][:1] != ["Приложение Часы"]:
            raise AssertionError(f"non-Latin mismatch: {non_latin['names']}")
        cjk = search(port, session, "音乐播放器")
        if cjk["names"][:1] != ["音乐播放器"]:
            raise AssertionError(f"CJK mismatch: {cjk['names']}")
        note(port, session, "search-nonlatin.png")

        repeated = search(port, session, "clock clock")
        if not {"Clock", "Alarm Clock"}.issubset(set(repeated["names"])):
            raise AssertionError(f"repeated token mismatch: {repeated['names']}")

        missing = search(port, session, "zzzz no such")
        if missing["total"] != 0:
            raise AssertionError(f"no-match total: {missing}")
        wait_for_text(port, session, "No matching applications")
        note(port, session, "search-nomatch.png")
        click_text(port, session, "Clear search")
        cleared = wait_results(port, session, "", condition=lambda state: state["total"] == 50_000)
        if cleared["names"][:1] != ["Alarm Clock"]:
            raise AssertionError(f"browse order mismatch: {cleared['names'][:3]}")

        # Ctrl+F focuses and selects; Escape clears when no dialog is active.
        search(port, session, "gimp")
        execute(
            port,
            session,
            """
            document.querySelector('#catalog-search').blur();
            window.dispatchEvent(new KeyboardEvent('keydown', {
                key: 'f', code: 'KeyF', ctrlKey: true, bubbles: true, cancelable: true,
            }));
            return true;
            """,
        )
        focus = execute(
            port,
            session,
            """
            const element = document.activeElement;
            return element ? {
                id: element.id,
                start: element.selectionStart,
                end: element.selectionEnd,
                length: element.value.length,
            } : null;
            """,
        )
        if not focus or focus["id"] != "catalog-search" or focus["end"] != focus["length"]:
            raise AssertionError(f"Ctrl+F did not focus and select search: {focus}")
        execute(
            port,
            session,
            """
            window.dispatchEvent(new KeyboardEvent('keydown', {
                key: 'Escape', code: 'Escape', bubbles: true, cancelable: true,
            }));
            """,
        )
        escaped = wait_results(port, session, "", condition=lambda state: state["total"] == 50_000)
        if escaped["names"][:1] != ["Alarm Clock"]:
            raise AssertionError("Escape did not clear the query")

        # IME composition does not search until composition ends.
        before_ime = wait_results(port, session, "")
        execute(
            port,
            session,
            """
            const element = document.querySelector('#catalog-search');
            element.focus();
            element.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: 'p' }));
            const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
            setter.call(element, 'paint qt');
            element.dispatchEvent(new Event('input', { bubbles: true }));
            return true;
            """,
        )
        time.sleep(0.5)
        during_ime = results_state(port, session)
        if during_ime["query"] != before_ime["query"]:
            raise AssertionError(f"search ran during composition: {during_ime}")
        execute(
            port,
            session,
            """
            const element = document.querySelector('#catalog-search');
            element.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: 'paint qt' }));
            return true;
            """,
        )
        after_ime = wait_results(port, session, "paint qt", condition=lambda state: state["names"] == ["Qt Paint"])
        note(port, session, "search-ime.png")
        print(f"IME_OK query={after_ime['query']}")

        # Delay the older response; the newer input must win and show loading.
        execute(
            port,
            session,
            """
            window.__s20_origOpen = XMLHttpRequest.prototype.open;
            window.__s20_origSend = XMLHttpRequest.prototype.send;
            XMLHttpRequest.prototype.open = function(method, url) {
                this.__s20Url = String(url);
                return window.__s20_origOpen.apply(this, arguments);
            };
            XMLHttpRequest.prototype.send = function() {
                if (String(this.__s20Url || '').includes('q=cloud') && this.onload) {
                    const xhr = this;
                    const originalLoad = this.onload;
                    const originalAbort = this.abort.bind(this);
                    xhr.__s20Pending = true;
                    this.onload = function(event) {
                        if (!xhr.__s20Pending) return;
                        setTimeout(() => {
                            if (!xhr.__s20Pending) return;
                            xhr.__s20Pending = false;
                            originalLoad.call(xhr, event);
                        }, 1200);
                    };
                    this.abort = function() {
                        if (xhr.__s20Pending) {
                            xhr.__s20Pending = false;
                            if (xhr.onabort) xhr.onabort();
                            return;
                        }
                        return originalAbort();
                    };
                }
                return window.__s20_origSend.apply(this, arguments);
            };
            return true;
            """,
        )
        set_input(port, session, "cloud")
        time.sleep(0.3)
        loading_text = body_text(port, session)
        if "Searching…" not in loading_text:
            raise AssertionError("loading state was not announced during search")
        searching_state = results_state(port, session)
        if searching_state.get("searching") != "true":
            raise AssertionError(f"results were not marked busy: {searching_state}")
        set_input(port, session, "gimp")
        stale_win = wait_results(port, session, "gimp", condition=lambda state: state["names"] == ["GIMP"])
        time.sleep(1.5)
        after_stale = results_state(port, session)
        if after_stale["query"] != "gimp" or after_stale["names"] != ["GIMP"]:
            raise AssertionError(f"stale response replaced the newer query: {after_stale}")
        execute(
            port,
            session,
            """
            XMLHttpRequest.prototype.open = window.__s20_origOpen;
            XMLHttpRequest.prototype.send = window.__s20_origSend;
            return true;
            """,
        )
        if execute(port, session, "return Boolean(document.querySelector('#inertia-error-dialog'));"):
            raise AssertionError("cancelled search opened the Inertia error dialog")
        print("STALE_RESPONSE_OK")

        # Query survives a source toggle and Back restores the earlier visit.
        search(port, session, "clock")
        execute(port, session, "window.scrollTo(0, document.body.scrollHeight); return window.scrollY;")
        scroll_before = execute(port, session, "return window.scrollY;")
        click_text(port, session, "Search")
        wait_results(port, session, "clock")
        click_text(port, session, "Budget source A")
        filtered = wait_results(
            port,
            session,
            "clock",
            source_key="a" * 32,
            condition=lambda state: len(state["names"]) > 0 and state["names"][0] == "Clock",
        )
        input_value = execute(port, session, "return document.querySelector('#catalog-search').value;")
        if input_value != "clock":
            raise AssertionError(f"source toggle lost query: {input_value!r}")
        wait_for_text(port, session, "1 source")
        note(port, session, "search-source-filter.png")
        execute(port, session, "window.history.back(); return true;")
        back = wait_results(
            port,
            session,
            "clock",
            source_key="",
            condition=lambda state: any(name in state["text"] for name in ("2 sources", "1 source")),
        )
        back_value = execute(port, session, "return document.querySelector('#catalog-search').value;")
        if back_value != "clock":
            raise AssertionError(f"Back lost query: {back_value!r}")
        print(f"SOURCE_TOGGLE_AND_BACK_OK scroll_before={scroll_before} names={filtered['names'][:2]}")
        click_text(port, session, "All sources")
        wait_results(port, session, "clock", source_key="")
        click_text(port, session, "Clear")
        wait_results(port, session, "", condition=lambda state: state["total"] == 50_000)

        # Page boundary and active generation replacement between pages.
        click_text(port, session, "Next")
        wait_results(
            port,
            session,
            "",
            page_number=2,
            condition=lambda state: "Page 2 · 30 per page" in state["text"],
        )
        note(port, session, "search-page2.png")
        import sqlite3

        connection = sqlite3.connect(database, timeout=30)
        try:
            connection.execute("PRAGMA busy_timeout=30000")
            with connection:
                native_id = "org.example.fresh-after-change"
                app_key = search_seed.single_v1_key("a" * 32, native_id)
                connection.execute(
                    "INSERT INTO offers (source_id, generation, offer_key, app_key, provider, profile, "
                    "native_id, version, arch, channel, display_name, summary, group_name, group_summary, "
                    "canonical_id, edition, release_line, auto_allowed, group_registry_version, aliases_json, "
                    "icon_digest, artifact_pin, download_bytes, installed_bytes, metadata_json, created_at) "
                    "VALUES (1, 'generation-a2', ?, ?, 'portable', 'portable', ?, '1.0', 'x86_64', 'stable', "
                    "'Fresh Post Revision', NULL, NULL, NULL, NULL, NULL, NULL, 0, 1, '[]', NULL, ?, 1024, "
                    "NULL, '{}', CURRENT_TIMESTAMP)",
                    (
                        search_seed.sha256_hex("fresh-after-change-offer"),
                        app_key,
                        native_id,
                        search_seed.sha256_hex("fresh-after-change-artifact"),
                    ),
                )
                connection.execute(
                    "UPDATE sources SET active_generation = 'generation-a2' WHERE public_key = ?",
                    ("a" * 32,),
                )
                connection.execute(
                    "UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1"
                )
        finally:
            connection.close()
        click_text(port, session, "Next")
        stale = wait_results(
            port,
            session,
            "",
            timeout=180,
            page_number=1,
            condition=lambda state: state["total"] == 25_001 and "Page 1 · 30 per page" in state["text"],
        )
        wait_for_text(port, session, "The catalog changed; showing page 1.")
        note(port, session, "search-revision-notice.png")
        fresh = search(port, session, "Fresh Post Revision", timeout=180)
        if fresh["names"] != ["Fresh Post Revision"]:
            raise AssertionError(f"replacement generation not visible: {fresh['names']}")

        # A disabled source stays visible with its reason and filters to empty.
        connection = sqlite3.connect(database, timeout=30)
        try:
            connection.execute("PRAGMA busy_timeout=30000")
            with connection:
                connection.execute("UPDATE sources SET enabled = 0 WHERE public_key = ?", (SOURCE_B,))
                connection.execute(
                    "UPDATE catalog_state SET revision = revision + 1, updated_at = CURRENT_TIMESTAMP WHERE id = 1"
                )
        finally:
            connection.close()
        execute(
            port,
            session,
            "location.href = '/?source_key=' + arguments[0];",
            [SOURCE_B],
        )
        wait_for_text(port, session, "The selected source is disabled; no applications are shown.", timeout=180)
        wait_for_text(port, session, "Budget source B · disabled")
        note(port, session, "search-disabled-source.png")
        if execute(port, session, "return Boolean(document.querySelector('#inertia-error-dialog'));"):
            raise AssertionError("Inertia error dialog remained open")
        print("SEARCH_JOURNEY_PASS")
        return 0
    finally:
        if process is not None:
            stop_driver(process, port, session)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SEARCH_JOURNEY_FAIL: {error}", file=sys.stderr, flush=True)
        raise
