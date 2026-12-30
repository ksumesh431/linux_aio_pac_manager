#!/usr/bin/env python3
"""The update review and an app that is being updated, in the real window.

No real format can be updated yet, so a saved review stands in for one.
Everything is used by keyboard only. Uses its own data folder.
"""
import hashlib
import json
import shutil
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import selection_live as live

UPDATING, REVIEWED = "a" * 32, "b" * 32
INTERRUPTED, REVIEW = "c" * 32, "d" * 32
TAB, ENTER, SPACE, SHIFT = "\ue004", "\ue007", " ", "\ue008"
failed = []


def check(ok, what, detail=""):
    print(("PASS " if ok else "FAIL ") + what, detail, flush=True)
    if not ok:
        failed.append(what)


def plan(operation, installation, name):
    return {
        "operationKey": operation, "kind": "update", "marker": name,
        "requiredAcknowledgements": ["new_permissions"],
        "update": {
            "installationKey": installation, "operationKey": operation, "revision": 1,
            "receiptDigest": "0" * 64, "candidateDigest": "1" * 64, "displayName": name,
            "provider": "flatpak", "profile": "flatpak-user", "sourceLabel": "Example source",
            "sourceRevision": None, "offerKey": None, "currentVersion": "1.0.0", "candidateVersion": "2.0.0",
            "currentPin": "2" * 64, "candidatePin": "3" * 64, "retainedDataLabel": "App data is kept",
            "details": {"permissionChanges": ["Adds: network"], "dependencyChanges": [],
                        "downloadBytes": 1500000, "diskBytes": None},
            "effects": ["Replace version 1.0.0 with 2.0.0 in this copy only"],
            "warnings": ["This version asks for network access."],
        },
    }


def seed(database):
    now = time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime())
    later = time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(time.time() + 900))
    with sqlite3.connect(database, timeout=30) as db:
        for key, name, state in [(UPDATING, "Clock", "updating"), (REVIEWED, "Notes", "installed")]:
            digest = hashlib.sha256(key.encode()).hexdigest()
            db.execute(
                """INSERT INTO installations (public_key, ownership_key, app_key, provider, profile, native_id,
                version, arch, channel, display_name, state, revision, origin_json, artifact_pin,
                created_by_operation_key, installed_at, created_at, updated_at)
                VALUES (?, ?, ?, 'flatpak', 'flatpak-user', ?, '1.0.0', 'x86_64', 'stable', ?, ?, 1,
                '{"kind":"repository","label":"Example source"}', ?, ?, ?, ?, ?)""",
                (key, digest, digest, "org.example." + name, name, state, digest, key, now, now, now))
        for key, app, name, state in [(INTERRUPTED, UPDATING, "Clock", "needs_repair"),
                                      (REVIEW, REVIEWED, "Notes", "awaiting_review")]:
            text = json.dumps(plan(key, app, name), separators=(",", ":"))
            db.execute(
                """INSERT INTO operations (public_key, request_key, request_digest, kind, state, revision,
                cancel_requested, installation_key, display_label, intent_json, plan_json, plan_digest,
                expires_at, created_at, updated_at)
                VALUES (?, ?, ?, 'update', ?, 1, 0, ?, ?, '{"marker":"update"}', ?, ?, ?, ?, ?)""",
                (key, key, key, state, app, name, text, hashlib.sha256(text.encode()).hexdigest(), later, now, now))


def main():
    root = Path(tempfile.mkdtemp(prefix="aio-update-review-", dir=Path.home() / ".cache"))
    ca = "/etc/ssl/certs/ca-certificates.crt"
    session = live.start_driver(str(root), ca)
    live.stop_driver(*session)
    seed(root / "data/com.kp.aiopacmanager/aio-pac-manager.sqlite")
    process, port, session = live.start_driver(str(root), ca)

    def key(value, shift=False):
        steps = [{"type": "keyDown", "value": value}, {"type": "keyUp", "value": value}]
        if shift:
            steps = [{"type": "keyDown", "value": SHIFT}, *steps, {"type": "keyUp", "value": SHIFT}]
        live.request(port, "POST", f"/session/{session}/actions",
                     {"actions": [{"type": "key", "id": "keyboard", "actions": steps}]})

    def focused():
        return live.execute(port, session, """const e = document.activeElement;
            if (!e || e === document.body) return null;
            const c = getComputedStyle(e);
            return {text: (e.closest('label') || e).textContent.trim(),
                    ring: e.matches(':focus-visible') && c.outlineStyle !== 'none' && parseFloat(c.outlineWidth) >= 1};""")

    def tab_to(text):
        for _ in range(40):
            key(TAB)
            now = focused()
            if now and now["text"] == text:
                return now
        return None

    def go(path, text):
        live.execute(port, session, f"location.href = '{path}'; return true;")
        time.sleep(1)
        live.wait_for_text(port, session, text)

    try:
        go("/installed", "This app is being updated.")
        link = tab_to("Open the update")
        check(bool(link) and link["ring"], "the updating app links to its update, with visible focus", link)
        rows = live.execute(port, session, """return [...document.querySelectorAll('li')]
            .filter(e => e.textContent.includes('being updated')).map(e => [...e.querySelectorAll('button')]
            .map(b => b.textContent.trim()))""")
        check(rows == [[]], "the updating app offers no other action", rows)
        key(ENTER)
        live.wait_for_text(port, session, "This operation needs a check")
        button = tab_to("Check again")
        check(bool(button) and button["ring"], "the interrupted update offers Check again", button)

        go(f"/activity/{REVIEW}", "Update details")
        text = live.body_text(port, session)
        for part in ["Notes", "1.0.0 → 2.0.0", "Example source", "Adds: network", "1.5 MB", "Not known",
                     "App data is kept", "This version asks for network access."]:
            check(part in text, f"the review shows: {part}")
        live.note(port, session, "update-review.png")
        box = tab_to("new permissions")
        check(bool(box) and box["ring"], "the checkbox can be reached, with visible focus", box)
        button = tab_to("Update")
        check(bool(button) and button["ring"], "the Update button can be reached, with visible focus", button)
        key(ENTER)
        time.sleep(1)
        check("Review the plan" in live.body_text(port, session), "nothing starts without the checkbox")
        for _ in range(40):
            now = focused()
            if now and now["text"] == "new permissions":
                break
            key(TAB, shift=True)
        key(SPACE)
        tab_to("Update")
        key(ENTER)
        live.wait_for_text(port, session, "Failed")
        check(True, "without a real provider the update ends as failed")
    finally:
        live.stop_driver(process, port, session)
        shutil.rmtree(root, ignore_errors=True)
    print(f"{len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
