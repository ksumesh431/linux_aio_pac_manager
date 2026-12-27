#!/usr/bin/env python3
"""Split src/services/installations.rs into one file per app format. Moves code, changes none.

Run once from the project root:  python3 docs/plan/guides/files/split_installations.py
"""
import re
import sys
from pathlib import Path

SOURCE = Path("src/services/installations.rs")
FOLDER = Path("src/services/installations")

# The first rule that matches an item's name decides its file.
# Everything without a rule stays in mod.rs.
RULES = [
    ("recipe", r"recipe|Recipe|aur_source"),
    ("deb", r"deb_|Deb|_deb"),
    ("rpm", r"rpm_|Rpm|_rpm"),
    ("pacman", r"pacman|Pacman"),
    ("apk", r"apk|Apk"),
    ("xbps", r"xbps|Xbps"),
    ("slackware", r"slackware|Slack"),
    ("flatpak", r"^(?!FLATPAK_).*(flatpak|Flatpak)"),
    ("native", r"native|PublishedEntry|authorization|link_or_copy"),
    ("guest", r"guest"),
    ("portable", r"^(InstallPlan|TarPlan|plan_install|apply_install|stage_and_publish|PublishSpec|publish_portable"
                 r"|discard_portable_entry|complete_publication|observe_install_key|verify_published|CopyState"
                 r"|inspect_copy|apply_check|verify_inventory|collect_payload|tar_family_refusal|image_failure"
                 r"|image_apply_failure|fallback_name|write_plan_file|inventory_json)$|tar_install|_tar$"),
]


def split_items(text):
    """Return the top-level items of rustfmt-formatted code, each with its comments and attributes."""
    items, current, open_item = [], [], False
    for line in text.splitlines(keepends=True):
        if not current and not line.strip():
            continue
        current.append(line)
        starts = re.match(r"(pub(\([^)]*\))? )?(async |unsafe |const )*(fn|struct|enum|impl|const|static|use|mod|type|trait)\b", line)
        if starts:
            open_item = True
        one_line = open_item and starts and line.rstrip().endswith((";", "}"))
        if one_line or (open_item and re.match(r"[})\]]+;?\s*$", line)):
            items.append("".join(current))
            current, open_item = [], False
    if "".join(current).strip():
        sys.exit("The file ended inside an item. Run cargo fmt first.")
    return items


def name_of(item):
    match = re.search(r"^(?:pub(?:\([^)]*\))? )?(?:async |const )*(fn|struct|enum|const|static|mod|use|impl)\s+(.*)", item, re.M)
    kind, rest = match.groups()
    if kind == "impl":
        rest = re.sub(r"^<[^>]*>\s*", "", rest).split(" for ")[-1]
    return kind, re.match(r"[\w:]+", rest).group(0) if kind != "use" else ""


def share(item):
    """Let the other files of this folder use an item that was private to the old file."""
    item = re.sub(r"^(async fn|fn|struct|enum|const)\b", r"pub(super) \1", item, count=1, flags=re.M)
    if re.search(r"^pub\(super\) struct\b", item, re.M):
        item = re.sub(r"^    (\w+: )", r"    pub(super) \1", item, flags=re.M)
    if re.search(r"^impl\b", item, re.M) and not re.search(r"^impl.* for ", item, re.M):
        item = re.sub(r"^    ((?:async |const )*fn )", r"    pub(super) \1", item, flags=re.M)
    return item


def main():
    if not SOURCE.exists():
        sys.exit("src/services/installations.rs is missing: it was split already, or this is the wrong folder.")
    text = SOURCE.read_text()
    header, body = re.match(r"((?://![^\n]*\n)*)\n?(.*)", text, re.S).groups()
    files = {name: [] for name, _ in RULES}
    kept = []
    for item in split_items(body):
        kind, name = name_of(item)
        target = next((file for file, rule in RULES if kind not in ("use", "mod") and re.search(rule, name)), None)
        (files[target] if target else kept).append(item)
    empty = [name for name, items in files.items() if not items]
    if empty:
        sys.exit(f"No item matched {empty}. Check the rules. Nothing was changed.")

    def lines(items):
        return sum(item.count("\n") + 1 for item in items)

    uses = [item for item in kept if name_of(item)[0] == "use"]
    rest = [item for item in kept if name_of(item)[0] not in ("use", "mod")]
    mods = sorted([item.strip() for item in kept if name_of(item)[0] == "mod"] + [f"mod {name};" for name in files])
    # A file without public items may not be re-exported as public.
    exports = "".join(
        f"{'pub ' if re.search('^pub ', ''.join(files[name]), re.M) else ''}use {name}::*;\n" for name in sorted(files)
    )
    FOLDER.mkdir(exist_ok=True)
    mod = header + "\n" + "".join(uses) + "\n" + "\n".join(mods) + "\n\n" + exports + "\n" + "\n".join(rest)
    (FOLDER / "mod.rs").write_text(mod)
    for name, items in files.items():
        (FOLDER / f"{name}.rs").write_text("use super::*;\n\n" + "\n".join(share(item) for item in items))
    SOURCE.unlink()
    print(f"mod.rs {lines(rest)} lines")
    for name, items in files.items():
        print(f"{name}.rs {lines(items)} lines")


if __name__ == "__main__":
    main()
