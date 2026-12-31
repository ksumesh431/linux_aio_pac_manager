#!/usr/bin/env python3
"""Update a signed archive app in the real window, by keyboard, and survive two hard stops.

Serves its own signed source on loopback HTTPS and keeps everything in a temporary
folder. Needs a debug desktop. The native file picker is not driven here.
"""
import base64
import shutil
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import flatpak_update as keyboard
import selection_live as live
import updates_lifecycle as signed
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

check, Window = keyboard.check, keyboard.Window
keyboard.CA = signed.CA


class Lab:
    def __init__(self, root):
        self.data = root / "data/com.kp.aiopacmanager"
        self.database = self.data / "aio-pac-manager.sqlite"
        self.key = Ed25519PrivateKey.generate()
        self.state, self.sequence = signed.OriginState(), 0
        self.port = live.free_port()
        self.first = self.publish("1.9.0")
        self.server = signed.start_origin(self.state, self.port)

    def publish(self, version):
        data, name = signed.tar_app(version, version), f"Clock-{version}.tar.gz"
        self.sequence += 1
        with self.state.lock:
            self.state.artifacts[name] = data
            self.state.index = signed.envelope(self.key, self.sequence, [signed.entry(version, name, data)])
        return data

    def seed(self):
        raw = self.key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
        public = base64.b64encode(raw).decode()
        signed.seed_database(self.database, public, signed.sha256(public.encode()), signed.sha256(b"offer"),
                             signed.sha256(self.first), len(self.first), self.port)

    def one(self, sql):
        return live.db_scalar(self.database, sql)

    def row(self):
        return self.one("SELECT state, problem_code, version FROM installations")

    def operation(self):
        return self.one("SELECT state, error_code FROM operations ORDER BY id DESC LIMIT 1")

    def files(self):
        """The version whose files are in place."""
        key = self.one("SELECT public_key FROM installations")[0]
        return (self.data / "apps" / key / "payload/salt.txt").read_text()

    def leftovers(self):
        key = self.one("SELECT public_key FROM operations WHERE kind = 'update' ORDER BY id DESC LIMIT 1")[0]
        return (self.data / "staging" / key).exists()


def start_update(window, first=False):
    """Check for updates and press Update, by keyboard."""
    window.go("/installed", "Clock")
    ring = [window.press("Check for updates" if "Check for updates" in window.text() else "Check again")]
    window.wait("Review the plan")
    ring.append(window.press("Check for updates"))
    window.wait("Update check complete")
    window.go("/installed", "Update available")
    ring.append(window.press("Review update"))
    window.wait("Update details")
    if first:
        live.note(window.port, window.session, "portable-update-review.png")
    ring.append(window.press("Update"))
    if first:
        check(all(ring), "every button on the way shows visible focus", ring)


def stopped_update(root, lab, pause, version):
    window = Window(root, **{pause: "25000"})
    lab.publish(version)
    before = lab.files()
    start_update(window)
    keyboard.wait_for_step(lab, "effect")
    for _ in range(400 if "AFTER" in pause else 20):
        if lab.files() != before:
            break
        time.sleep(0.05)
    window.kill()


def main():
    root = Path(tempfile.mkdtemp(prefix="aio-portable-update-", dir=Path.home() / ".cache"))
    lab = Lab(root)
    try:
        Window(root).stop()
        lab.seed()
        window = Window(root)
        window.go("/?show_sources=1", "Install from Fixture Origin")
        window.press("Install from Fixture Origin")
        window.wait("Review the plan")
        window.press("Install")
        window.wait("is ready in the library")

        lab.publish("1.10.0")
        start_update(window, first=True)
        window.wait("Updated")
        check(lab.files() == "1.10.0" and lab.row() == ("installed", None, "1.10.0"),
              "the new version replaced the old one", lab.row())
        check(not lab.leftovers(), "the old copy was cleaned up")
        window.stop()

        stopped_update(root, lab, "AIO_S28B_PAUSE_BEFORE_SWITCH_MS", "1.11.0")
        check(lab.files() == "1.10.0", "stopped before the swap: the old files are in place", lab.files())
        window = Window(root)
        keyboard.recover(window, lab)
        check(lab.row() == ("installed", None, "1.10.0") and lab.operation()[0] == "failed",
              "Check again: the old version can be used again", (lab.row(), lab.operation()))
        check(not lab.leftovers(), "the unused new copy was cleaned up")
        window.stop()

        stopped_update(root, lab, "AIO_S28B_PAUSE_AFTER_SWITCH_MS", "1.12.0")
        check(lab.files() == "1.12.0", "stopped after the swap: the new files are in place", lab.files())
        window = Window(root)
        keyboard.recover(window, lab)
        check(lab.row() == ("installed", None, "1.12.0") and lab.operation() == ("succeeded", None),
              "Check again: the update is finished, not repeated", (lab.row(), lab.operation()))
        check(not lab.leftovers(), "nothing is left behind")

        window.go("/installed", "1.12.0")
        window.press("Open")
        for _ in range(100):
            if ran := list((lab.data / "apps").rglob("launch-probe-ran")):
                break
            time.sleep(0.1)
        check(bool(ran), "the updated app opens")
        window.press("Remove…")
        window.wait("Review the plan")
        window.press("Remove")
        window.wait("Removed")
        check(lab.one("SELECT count(*) FROM installations WHERE state = 'installed'")[0] == 0,
              "the updated app can be removed")
    finally:
        if Window.current:
            Window.current.stop()
        lab.server.shutdown()
        shutil.rmtree(root, ignore_errors=True)
    print(f"{len(keyboard.failed)} failed")
    return 1 if keyboard.failed else 0


if __name__ == "__main__":
    sys.exit(main())
