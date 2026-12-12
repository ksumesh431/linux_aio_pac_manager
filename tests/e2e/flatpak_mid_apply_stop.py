#!/usr/bin/env python3
"""Kill the manager while a Flatpak transaction is applying, then recover twice."""

import json
import os
import shutil
import signal
import sqlite3
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
XDG_ROOT = os.environ.get("AIO_E2E_XDG_ROOT", "/tmp/aio-s10/midapply")
EXAMPLE = os.environ.get(
    "AIO_S10_EXAMPLE", os.path.join(ROOT, "target", "debug", "examples", "s10_mid_apply_stop")
)
MIGRATOR = os.environ.get(
    "AIO_S10_MIGRATOR", os.path.join(ROOT, "target", "debug", "linux_aio_pac_manager")
)
REMOTE = os.environ.get("AIO_S10_REMOTE", "slowfixture")
REFERENCE = os.environ.get("AIO_S10_REF", "app/org.example.Clock/x86_64/master")
RUNTIME = os.environ.get("AIO_S10_RUNTIME", "runtime/org.example.Platform/x86_64/master")
REPO = os.environ.get("AIO_S10_REPO", "/tmp/aio-s10/slowfixture/repo")
KEY = os.environ.get("AIO_S10_GPG_KEY", "/tmp/aio-s10/fixture/public.asc")
OPERATION_FILE = os.path.join(XDG_ROOT, "operation-key")
DATA = os.path.join(XDG_ROOT, "data")
CONFIG = os.path.join(XDG_ROOT, "config")
CACHE = os.path.join(XDG_ROOT, "cache")
MANAGER = os.path.join(DATA, "com.kp.aiopacmanager")
DATABASE = os.path.join(MANAGER, "aio-pac-manager.sqlite")


def env():
    value = dict(
        os.environ,
        XDG_DATA_HOME=DATA,
        XDG_CONFIG_HOME=CONFIG,
        XDG_CACHE_HOME=CACHE,
        DATABASE_URL=f"sqlite://{DATABASE}?mode=rwc",
        AIO_S10_OPERATION_FILE=OPERATION_FILE,
        AIO_S10_PHASE="apply",
        AIO_S10_REMOTE=REMOTE,
        AIO_S10_REF=REFERENCE,
        AIO_S10_PAUSE_AFTER_TRANSACTION_MS="15000",
    )
    return value


def flatpak(*args):
    return subprocess.run(["flatpak", "--user", *args], env=env(), capture_output=True, text=True)


def query(sql, parameters=()):
    with sqlite3.connect(DATABASE) as connection:
        return connection.execute(sql, parameters).fetchall()


def start(phase):
    run_env = env()
    run_env["AIO_S10_PHASE"] = phase
    return subprocess.Popen(
        [EXAMPLE],
        env=run_env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )


def wait_for_applying(process, timeout=120):
    end = time.time() + timeout
    while time.time() < end:
        if process.poll() is not None:
            raise RuntimeError("apply process exited before reaching applying")
        try:
            rows = query("SELECT state, phase FROM operations ORDER BY id DESC LIMIT 1")
            if rows and rows[0][0] == "applying":
                return
        except sqlite3.Error:
            pass
        time.sleep(0.02)
    raise RuntimeError("operation never reached applying")


def main():
    if not os.path.isfile(EXAMPLE):
        print(f"helper missing: {EXAMPLE}", file=sys.stderr)
        return 1
    if not os.path.isdir(REPO):
        print(f"slow fixture missing: {REPO}", file=sys.stderr)
        return 1
    shutil.rmtree(XDG_ROOT, ignore_errors=True)
    for path in (DATA, CONFIG, CACHE, MANAGER):
        os.makedirs(path, exist_ok=True)
    flatpak("remote-add", "--if-not-exists", f"--gpg-import={KEY}", REMOTE, f"file://{REPO}")
    flatpak("install", "-y", REMOTE, RUNTIME)
    flatpak("uninstall", "-y", REFERENCE)
    migrate = subprocess.run([MIGRATOR, "migrate"], env=env(), capture_output=True, text=True)
    if migrate.returncode != 0:
        raise RuntimeError(f"migration failed: {migrate.stderr} {migrate.stdout}")
    before_system = subprocess.run(
        ["flatpak", "--system", "list", "--app", "--columns=ref"], capture_output=True, text=True
    ).stdout

    apply_process = start("apply")
    wait_for_applying(apply_process)
    # Wait until Flatpak has deployed the ref, while the debug fault hook holds
    # the manager before it can write the receipt.
    end = time.time() + 60
    deployed = False
    while time.time() < end:
        if apply_process.poll() is not None:
            break
        listed = flatpak("list", "--app", "--columns=ref").stdout
        if REFERENCE.replace("app/", "") in listed:
            deployed = True
            break
        time.sleep(0.05)
    if not deployed:
        raise RuntimeError("the transaction never deployed the app ref")
    apply_process.kill()
    apply_process.wait(timeout=10)
    state = query("SELECT state FROM operations ORDER BY id DESC LIMIT 1")[0][0]
    print(f"killed while state={state}")
    if state != "applying":
        raise AssertionError(f"unexpected state after kill: {state}")

    outputs = []
    for attempt in (1, 2):
        recover = start("recover")
        output, _ = recover.communicate(timeout=180)
        outputs.append(output)
        print(f"recover {attempt}: {output.strip().splitlines()[-1] if output.strip() else 'no output'}")
    final_state = query("SELECT state, error_code FROM operations ORDER BY id DESC LIMIT 1")[0]
    if final_state[0] != "succeeded":
        raise AssertionError(f"recovery did not finish the exact effect: {final_state}")
    if outputs[-1] != outputs[-2]:
        raise AssertionError("second recovery changed the operation result")

    rows = query("SELECT state, receipt_digest, locator_json FROM installations ORDER BY id DESC")
    user_refs = flatpak("list", "--app", "--columns=ref").stdout.strip().splitlines()
    if len(user_refs) != 1 or user_refs[0] != REFERENCE.replace("app/", ""):
        raise AssertionError(f"unexpected user refs: {user_refs}")
    if not rows or rows[0][0] != "installed" or not rows[0][1] or not rows[0][2]:
        raise AssertionError("installed ref has no committed receipt")
    runtime_refs = flatpak("list", "--runtime", "--columns=ref").stdout
    if RUNTIME.removeprefix("runtime/") not in runtime_refs:
        raise AssertionError("the shared runtime was lost")
    after_system = subprocess.run(
        ["flatpak", "--system", "list", "--app", "--columns=ref"], capture_output=True, text=True
    ).stdout
    if before_system != after_system:
        raise AssertionError("the system installation changed")
    menu = os.path.join(DATA, "flatpak", "exports", "share", "applications")
    entries = [name for name in os.listdir(menu) if name.endswith(".desktop")] if os.path.isdir(menu) else []
    if len(entries) > 1:
        raise AssertionError(f"duplicate menu entries: {entries}")
    flatpak("uninstall", "-y", REFERENCE)
    print(f"final state={final_state}, user_refs={user_refs}, menu_entries={entries}")
    print("MID_APPLY_STOP_PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
