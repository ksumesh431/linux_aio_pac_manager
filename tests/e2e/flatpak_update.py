#!/usr/bin/env python3
"""Update a real signed Flatpak in the real window, by keyboard, and survive two hard stops.

Builds its own signed repository and Flatpak folders, so the user's own Flatpaks
are never touched. Needs a debug desktop built with `--features flatpak`.
"""
import base64
import json
import os
import secrets
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import selection_live as live

FIXTURE = Path(__file__).parent.parent / "fixtures/flatpak/build-fixture.sh"
APP, OTHER = "org.example.Clock", "org.example.Phrases"
TAB, ENTER = "\ue004", "\ue007"
CA = "/etc/ssl/certs/ca-certificates.crt"
failed = []


def check(ok, what, detail=""):
    print(("PASS " if ok else "FAIL ") + what, detail, flush=True)
    if not ok:
        failed.append(what)


class Window:
    current = None

    def __init__(self, root, **pause):
        os.environ.update(pause)
        try:
            self.process, self.port, self.session = live.start_driver(str(root), CA)
        finally:
            for name in pause:
                del os.environ[name]
        Window.current = self

    def stop(self):
        Window.current = None
        live.stop_driver(self.process, self.port, self.session)

    def kill(self):
        Window.current = None
        os.killpg(self.process.pid, signal.SIGKILL)
        self.process.wait(timeout=10)
        time.sleep(1)

    def go(self, path, text):
        live.execute(self.port, self.session, f"location.href = '{path}'; return true;")
        time.sleep(1)
        live.wait_for_text(self.port, self.session, text)

    def wait(self, text):
        live.wait_for_reloaded_text(self.port, self.session, text)

    def text(self):
        return live.body_text(self.port, self.session)

    def key(self, value):
        steps = [{"type": "keyDown", "value": value}, {"type": "keyUp", "value": value}]
        live.request(self.port, "POST", f"/session/{self.session}/actions",
                     {"actions": [{"type": "key", "id": "keyboard", "actions": steps}]})

    def press(self, text):
        """Tab to a button and press Enter. Returns whether its focus was visible."""
        for _ in range(60):
            self.key(TAB)
            now = live.execute(self.port, self.session, """const e = document.activeElement;
                if (!e || e === document.body) return null;
                const c = getComputedStyle(e);
                return {text: e.textContent.trim(), ring: e.matches(':focus-visible')
                    && c.outlineStyle !== 'none' && parseFloat(c.outlineWidth) >= 1};""")
            if now and now["text"] == text:
                self.key(ENTER)
                time.sleep(1)
                return now["ring"]
        raise RuntimeError(f"no button {text!r} by keyboard: {self.text()[:600]}")


class Lab:
    def __init__(self, root):
        self.root, self.dir = root, root / "lab"
        subprocess.run([FIXTURE, self.dir], check=True, capture_output=True)
        (root / "data").symlink_to(self.dir / "userdata")
        self.database = root / "data/com.kp.aiopacmanager/aio-pac-manager.sqlite"
        self.env = dict(os.environ, XDG_DATA_HOME=str(self.dir / "userdata"),
                        XDG_CONFIG_HOME=str(self.dir / "userconfig"), XDG_CACHE_HOME=str(self.dir / "usercache"))

    def bump(self):
        subprocess.run([FIXTURE, self.dir, "--bump"], check=True, capture_output=True)

    def flatpak(self, *args):
        return subprocess.run(["flatpak", "--user", *args], env=self.env, check=True,
                              capture_output=True, text=True).stdout

    def refs(self):
        rows = self.flatpak("list", "--columns=ref,active,origin").split("\n")
        return {row.split("\t")[0]: row.split("\t")[1:] for row in rows if row}

    def commit(self):
        return next(value[0] for name, value in self.refs().items() if name.startswith(APP + "/"))

    def one(self, sql):
        with sqlite3.connect(self.database, timeout=30) as db:
            return db.execute(sql).fetchone()

    def seed_source(self):
        config = json.dumps({"schema": 1, "base_url": f"file://{self.dir}/repo/", "remote": "fixture", "options": {}})
        key = base64.b64encode((self.dir / "public.asc").read_bytes()).decode()
        proof = json.dumps({"scheme": "gpg", "key_id": "fixture", "public_key": key, "fingerprint": "fixture"})
        with sqlite3.connect(self.database, timeout=30) as db:
            db.execute(
                """INSERT INTO sources (public_key, kind, profile, label, endpoint_key, config_json, revision,
                enabled, trust, verification_json, managed, locally_edited, created_at, updated_at)
                VALUES (?, 'flatpak', 'user-remote', 'Fixture Flatpak', ?, ?, 1, 1, 'gpg', ?, 1, 0,
                datetime('now'), datetime('now'))""",
                (secrets.token_hex(16), secrets.token_hex(16), config, proof))


def start_update(window, lab, first=False):
    """Check for updates and press Update, by keyboard."""
    window.go("/installed", "Clock")
    ring = [window.press("Check for updates" if first or "Check for updates" in window.text() else "Check again")]
    window.wait("Review the plan")
    ring.append(window.press("Check for updates"))
    window.wait("Update check complete")
    window.go("/installed", "Update available")
    if first:
        live.note(window.port, window.session, "flatpak-update-installed.png")
    ring.append(window.press("Review update"))
    window.wait("Update details")
    if first:
        live.note(window.port, window.session, "flatpak-update-review.png")
    before = lab.commit()
    ring.append(window.press("Update"))
    if first:
        check(all(ring), "every button on the way shows visible focus", ring)
    return before


def wait_for_step(lab, step):
    for _ in range(600):
        row = lab.one("SELECT state, checkpoint_json FROM operations ORDER BY id DESC LIMIT 1")
        if row[0] == "applying" and f'"updateStep":"{step}"' in (row[1] or ""):
            return
        time.sleep(0.05)
    raise RuntimeError(f"the update never reached {step}: {row}")


def stopped_update(root, lab, pause):
    window = Window(root, **{pause: "25000"})
    lab.bump()
    before = start_update(window, lab)
    wait_for_step(lab, "effect")
    if "AFTER" in pause:
        for _ in range(400):
            if lab.commit() != before:
                break
            time.sleep(0.05)
    else:
        time.sleep(1)
    window.kill()
    return before


def recover(window, lab):
    """The way out after a stop, by keyboard: Installed, Open the update, Check again."""
    window.go("/installed", "This app is being updated.")
    window.press("Open the update")
    live.wait_for_text(window.port, window.session, "This operation needs a check")
    window.press("Check again")
    for _ in range(200):
        operation = lab.one("SELECT state, error_code FROM operations ORDER BY id DESC LIMIT 1")
        if operation[0] in ("succeeded", "failed"):
            break
        time.sleep(0.1)
    return lab.one("SELECT state, problem_code, version FROM installations"), operation


def main():
    root = Path(tempfile.mkdtemp(prefix="aio-flatpak-update-", dir=Path.home() / ".cache"))
    try:
        lab = Lab(root)
        lab.flatpak("install", "--noninteractive", "fixture", OTHER)
        window = Window(root)
        lab.seed_source()
        window.go("/", "Flatpak applications")
        live.execute(window.port, window.session, """
            const row = [...document.querySelectorAll('li')].find(e => e.innerText.includes(arguments[0]));
            row.querySelector('button').click(); return true;""", [f"app/{APP}/x86_64/master"])
        window.wait("Review the plan")
        window.press("Install")
        window.wait("is ready in the library.")
        others = {name: value for name, value in lab.refs().items() if not name.startswith(APP + "/")}
        remotes = lab.flatpak("remotes", "--columns=name,url,options")

        lab.bump()
        before = start_update(window, lab, first=True)
        window.wait("Updated")
        check(lab.commit() != before, "Flatpak itself reports the new version", f"{before} -> {lab.commit()}")
        window.go("/installed", "Clock")
        check("Open" in window.text() and lab.commit()[:12] in window.text(), "Installed shows the new version")
        window.press("Open")
        time.sleep(1)
        check("could not" not in window.text().lower(), "the updated app opens")
        window.stop()

        before = stopped_update(root, lab, "AIO_S29_PAUSE_BEFORE_SWITCH_MS")
        check(lab.commit() == before, "stopped before the switch: the old version is installed")
        window = Window(root)
        state, operation = recover(window, lab)
        check(state == ("installed", None, before[:12]) and operation == ("failed", "interrupted_update"),
              "Check again: the old version can be used again", (state, operation))
        window.stop()

        before = stopped_update(root, lab, "AIO_S29_PAUSE_AFTER_SWITCH_MS")
        after = lab.commit()
        check(after != before, "stopped after the switch: the new version is installed")
        window = Window(root)
        state, operation = recover(window, lab)
        check(state == ("installed", None, after[:12]) and operation == ("succeeded", None),
              "Check again: the update is finished, not repeated", (state, operation))

        now = {name: value for name, value in lab.refs().items() if not name.startswith(APP + "/")}
        check(now == others, "other apps, translations and runtimes did not change")
        check(lab.flatpak("remotes", "--columns=name,url,options") == remotes, "the remotes did not change")
        window.go("/installed", after[:12])
        window.press("Remove…")
        window.wait("Review the plan")
        window.press("Remove")
        window.wait("Removed")
        check(not any(name.startswith(APP + "/") for name in lab.refs()), "the updated app can be removed")
    finally:
        if Window.current:
            Window.current.stop()
        shutil.rmtree(root, ignore_errors=True)
    print(f"{len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
