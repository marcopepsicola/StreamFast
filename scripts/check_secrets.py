#!/usr/bin/env python3
"""Check objects in a git range for secrets from a StreamFast config.

Usage:
    python scripts/check_secrets.py --config <config.json> [--range origin/main..HEAD]

The script searches bytes of new blobs, their paths, and raw commit objects in
the range. It prints counts only, never secret values.

Exit codes:
    0  clean
    1  secret found
    2  could not check
"""

import base64
import json
import os
import re
import subprocess
import sys
from urllib.parse import quote, quote_plus, urlsplit


DEFAULT_RANGE = "origin/main..HEAD"


class CheckError(Exception):
    """Base class for expected check failures."""


class UsageError(CheckError):
    pass


class ConfigError(CheckError):
    pass


class GitError(CheckError):
    pass


class EmptyRange(CheckError):
    pass


class Check:
    def __init__(self, label, forms, case_insensitive=False):
        self.label = label
        self.forms = forms
        self.case_insensitive = case_insensitive


def _unique_forms(values):
    """Return distinct non-empty byte forms in stable order."""
    out = []
    seen = set()
    for value in values:
        if isinstance(value, str):
            value = value.encode("utf-8")
        if not value or value in seen:
            continue
        seen.add(value)
        out.append(value)
    return out


def _percent_forms(text):
    forms = []
    for fn in (quote, quote_plus):
        encoded = fn(text, safe="")
        forms.append(encoded)
        # Add a lowercase-hex variant when hex digits have letters.
        lower_hex = re.sub(
            r"%[0-9A-F]{2}",
            lambda m: m.group(0).lower(),
            encoded,
        )
        forms.append(lower_hex)
    return forms


def _json_forms(text):
    forms = []
    for ensure_ascii in (True, False):
        form = json.dumps(text, ensure_ascii=ensure_ascii)[1:-1]
        forms.append(form)
        upper_hex = re.sub(
            r"\\u([0-9a-f]{4})",
            lambda m: "\\u" + m.group(1).upper(),
            form,
        )
        forms.append(upper_hex)
    return forms


def _prefixed_forms(forms, case_insensitive):
    if not case_insensitive:
        return _unique_forms(forms)
    lower_forms = []
    for form in forms:
        if isinstance(form, str):
            form = form.encode("utf-8")
        lower_forms.append(form.lower())
    return _unique_forms(lower_forms)


def _find_tmdb_values(node, out):
    if isinstance(node, dict):
        for key, value in node.items():
            if isinstance(key, str) and "tmdb" in key.lower():
                if isinstance(value, str) and value != "":
                    out.append(value)
            _find_tmdb_values(value, out)
    elif isinstance(node, list):
        for value in node:
            _find_tmdb_values(value, out)


def _require_string(cfg, field):
    value = cfg.get(field)
    if not isinstance(value, str) or value == "":
        raise ConfigError(field)
    if len(value) < 4:
        raise ConfigError(field)
    return value


def load_config(path):
    with open(path, "rb") as handle:
        raw = handle.read()
    try:
        text = raw.decode("utf-8-sig")
    except UnicodeDecodeError as exc:
        raise ConfigError("encoding") from exc
    try:
        cfg = json.loads(text)
    except Exception as exc:
        raise ConfigError("json") from exc
    if not isinstance(cfg, dict):
        raise ConfigError("object")

    base_url = cfg.get("base_url")
    if not isinstance(base_url, str) or base_url.strip() == "":
        raise ConfigError("base_url")
    try:
        host = urlsplit(base_url).hostname
    except Exception as exc:
        raise ConfigError("base_url") from exc
    if not host or len(host) < 4:
        raise ConfigError("base_url")

    uuid = _require_string(cfg, "uuid")
    password = _require_string(cfg, "password")

    tmdb_values = []
    _find_tmdb_values(cfg, tmdb_values)
    for value in tmdb_values:
        if len(value) < 4:
            raise ConfigError("tmdb")

    address_forms = _prefixed_forms([host], True)
    uuid_forms = _prefixed_forms([uuid], True)
    password_forms = []
    password_forms.extend([password])
    password_forms.extend(_percent_forms(password))
    password_forms.extend(_json_forms(password))
    b64 = base64.b64encode((uuid + ":" + password).encode("utf-8")).decode("ascii")
    password_forms.append(b64)

    checks = [
        Check("address", address_forms, True),
        Check("uuid", uuid_forms, True),
        Check("password", _unique_forms(password_forms), False),
    ]
    if tmdb_values:
        checks.append(
            Check("tmdb key", _unique_forms([v.encode("utf-8") for v in tmdb_values]), False)
        )
    return checks, bool(tmdb_values)


def _git(args, cwd=None):
    proc = subprocess.run(
        ["git", *args],
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if proc.returncode != 0:
        raise GitError(args[0] if args else "git")
    return proc.stdout


def find_repo_root():
    out = _git(["rev-parse", "--show-toplevel"])
    root = out.rstrip(b"\r\n")
    if not root:
        raise GitError("rev-parse")
    return os.fsdecode(root)


def parse_args(argv):
    config_path = None
    range_arg = DEFAULT_RANGE
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--config":
            if i + 1 >= len(argv):
                raise UsageError("config")
            config_path = argv[i + 1]
            i += 2
        elif arg.startswith("--config="):
            config_path = arg.split("=", 1)[1]
            i += 1
        elif arg == "--range":
            if i + 1 >= len(argv):
                raise UsageError("range")
            range_arg = argv[i + 1]
            i += 2
        elif arg.startswith("--range="):
            range_arg = arg.split("=", 1)[1]
            i += 1
        else:
            raise UsageError("argument")
    if config_path is None or config_path == "":
        raise UsageError("config")
    if range_arg is None or range_arg.strip() == "" or range_arg.startswith("-"):
        raise EmptyRange("range")
    return config_path, range_arg


def _find_all_positions(haystack, needle):
    positions = []
    pos = 0
    step = len(needle)
    if step == 0:
        return positions
    while True:
        idx = haystack.find(needle, pos)
        if idx < 0:
            break
        positions.append(idx)
        pos = idx + step
    return positions


def _public_spans(content):
    """Find byte ranges of PUBLIC_INSTANCES definitions in a ui.rs blob."""
    spans = []
    pattern = rb"(?m)^[ \t]*(?:pub[ \t]+)?const[ \t]+PUBLIC_INSTANCES\b"
    for match in re.finditer(pattern, content):
        start = match.start()
        end = content.find(b"];", match.end())
        if end >= 0:
            spans.append((start, end + 2))
    return spans


def _in_spans(position, spans):
    for start, end in spans:
        if start <= position < end:
            return True
    return False


def _search_all(data, checks):
    counts = {}
    lowered = None
    for chk in checks:
        total = 0
        hay = data
        if chk.case_insensitive:
            if lowered is None:
                lowered = data.lower()
            hay = lowered
        for form in chk.forms:
            needle = form.lower() if chk.case_insensitive else form
            total += hay.count(needle)
        counts[chk.label] = total
    return counts


def _search_address_ui(content, address_check):
    """Count address occurrences; inside PUBLIC_INSTANCES is public, rest leak."""
    lowered = content.lower()
    spans = _public_spans(content)
    public_count = 0
    leak_count = 0
    for form in address_check.forms:
        needle = form.lower()
        for pos in _find_all_positions(lowered, needle):
            if _in_spans(pos, spans):
                public_count += 1
            else:
                leak_count += 1
    return leak_count, public_count


def _search_blob_address(content, address_check, is_ui):
    if is_ui:
        return _search_address_ui(content, address_check)
    lowered = content.lower()
    count = 0
    for form in address_check.forms:
        count += lowered.count(form.lower())
    return count, 0


def _read_objects(root, oids):
    """Fetch raw objects with a single git cat-file --batch process."""
    if not oids:
        return {}
    payload = ("\n".join(oids) + "\n").encode("ascii")
    proc = subprocess.Popen(
        ["git", "cat-file", "--batch"],
        cwd=root,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    out, _ = proc.communicate(payload)
    if proc.returncode != 0:
        raise GitError("cat-file")

    result = {}
    pos = 0
    length = len(out)
    while pos < length:
        nl = out.find(b"\n", pos)
        if nl < 0:
            raise GitError("cat-file")
        header = out[pos:nl]
        pos = nl + 1
        parts = header.split()
        if len(parts) == 2 and parts[1] == b"missing":
            raise GitError("cat-file")
        if len(parts) != 3:
            raise GitError("cat-file")
        oid = parts[0].decode("ascii", "replace").lower()
        obj_type = parts[1].decode("ascii", "replace")
        try:
            size = int(parts[2])
        except ValueError as exc:
            raise GitError("cat-file") from exc
        body = out[pos : pos + size]
        pos += size
        if pos < length and out[pos : pos + 1] == b"\n":
            pos += 1
        result[oid] = (obj_type, body)
    return result


def run_check(config_path, range_arg):
    checks, has_tmdb = load_config(config_path)
    root = find_repo_root()

    commit_out = _git(["rev-list", range_arg], cwd=root)
    commits = [
        line.strip().decode("ascii")
        for line in commit_out.splitlines()
        if line.strip()
    ]
    if not commits:
        raise EmptyRange("range")

    objects_out = _git(["rev-list", "--objects", range_arg], cwd=root)
    object_order = []
    object_paths = {}
    for line in objects_out.split(b"\n"):
        if not line:
            continue
        parts = line.split(b" ", 1)
        if not parts or not parts[0]:
            continue
        oid = parts[0].decode("ascii", "replace").lower()
        path = parts[1] if len(parts) > 1 else None
        if oid not in object_paths:
            object_paths[oid] = []
            object_order.append(oid)
        if path is not None and path not in object_paths[oid]:
            object_paths[oid].append(path)

    request_order = list(object_order)
    seen_oids = set(request_order)
    for oid in commits:
        if oid not in seen_oids:
            request_order.append(oid)
            seen_oids.add(oid)

    objects = _read_objects(root, request_order)

    check_by_label = {chk.label: chk for chk in checks}
    labels = ["address", "uuid", "password"]
    if has_tmdb:
        labels.append("tmdb key")

    totals = {label: 0 for label in labels}
    public_total = 0
    files_searched = 0
    where = {label: {} for label in labels}

    def add_where(label, oid, display, count):
        if count <= 0:
            return
        key = (oid, display)
        where[label][key] = where[label].get(key, 0) + count

    def display_for(path, hidden):
        if path is None:
            return "(no path)"
        if hidden:
            return "<path hidden>"
        return path.decode("utf-8", "replace")

    def path_counts_for(path):
        counts = {}
        for chk in checks:
            path_counts = _search_all(path, [chk])
            counts[chk.label] = path_counts[chk.label]
        return counts

    for oid in object_order:
        paths = object_paths.get(oid, [])
        obj = objects.get(oid)
        if obj is None:
            raise GitError("cat-file")
        obj_type, body = obj

        # Search the paths belonging to this object.
        for path in paths:
            pcounts = path_counts_for(path)
            hidden = any(v > 0 for v in pcounts.values())
            for label, count in pcounts.items():
                if count > 0:
                    totals[label] += count
                    add_where(label, oid, display_for(path, hidden), count)

        if obj_type != "blob":
            continue

        files_searched += 1
        primary_path = paths[0] if paths else None
        primary_hidden = False
        if primary_path is not None:
            pc = path_counts_for(primary_path)
            primary_hidden = any(v > 0 for v in pc.values())

        content_counts = {}
        is_ui = any(path == b"src/ui.rs" for path in paths)
        for chk in checks:
            if chk.label == "address":
                leak, public = _search_blob_address(body, chk, is_ui)
                content_counts["address"] = leak
                public_total += public
            else:
                c = _search_all(body, [chk])[chk.label]
                content_counts[chk.label] = c
        for label, count in content_counts.items():
            if count > 0:
                totals[label] += count
                add_where(
                    label,
                    oid,
                    display_for(primary_path, primary_hidden),
                    count,
                )

    # Search each raw commit object once.
    for oid in commits:
        obj = objects.get(oid)
        if obj is None:
            raise GitError("cat-file")
        obj_type, body = obj
        if obj_type != "commit":
            # Still try to find it; a range commit must be a commit object.
            raise GitError("cat-file")
        ccounts = _search_all(body, checks)
        for label, count in ccounts.items():
            if count > 0:
                totals[label] += count
                add_where(label, oid, "commit", count)

    lines = []
    lines.append(f"searched: {len(commits)} commits, {files_searched} files")
    for label in ["address", "uuid", "password"]:
        lines.append(f"{label}: {totals[label]}")
        if totals[label] > 0:
            for (oid, display), count in sorted(where[label].items()):
                lines.append(f"WHERE {oid[:7]} {display}: {count}")
    if has_tmdb:
        lines.append(f"tmdb key: {totals['tmdb key']}")
        if totals["tmdb key"] > 0:
            for (oid, display), count in sorted(where["tmdb key"].items()):
                lines.append(f"WHERE {oid[:7]} {display}: {count}")
    else:
        lines.append("tmdb key: not in config")
    lines.append(f"address in the app's public list: {public_total}")

    total_found = sum(totals.values())
    if total_found > 0:
        lines.append(f"RESULT: FOUND {total_found}")
        exit_code = 1
    else:
        lines.append("RESULT: clean")
        exit_code = 0
    return lines, exit_code


def main(argv=None):
    if argv is None:
        argv = sys.argv[1:]
    try:
        config_path, range_arg = parse_args(argv)
        lines, exit_code = run_check(config_path, range_arg)
        for line in lines:
            print(line)
        return exit_code
    except BaseException as exc:
        print(
            f"ERROR: cannot check ({type(exc).__name__})",
            file=sys.stderr,
        )
        return 2


if __name__ == "__main__":
    sys.exit(main())
