#!/usr/bin/env python3
"""Tests for scripts/check_secrets.py using invented secrets and temp repos."""

import base64
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from urllib.parse import quote, quote_plus

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SCRIPT = Path(__file__).resolve().parent / "check_secrets.py"
SCRATCH = PROJECT_ROOT / ".run" / "2.3" / "t9" / "c3"

HOST = "segreto.example.invalid"
UUID = "1234abcd-5e6f-4a7b-8c9d-0e1f2a3b4c5d"
PASSWORD = 'Z"q&\u00e99!w'


def percent_variants(text):
    out = []
    for fn in (quote, quote_plus):
        enc = fn(text, safe="")
        out.append(enc)
        out.append("".join(
            part.lower() if part.startswith("%") else part
            for part in _split_percent(enc)
        ))
    return out


def _split_percent(text):
    # Split into percent escapes and the rest, preserving order.
    out = []
    i = 0
    while i < len(text):
        if text[i] == "%" and i + 2 < len(text):
            out.append(text[i:i + 3])
            i += 3
        else:
            out.append(text[i])
            i += 1
    return out


def json_variants(text):
    return [
        json.dumps(text, ensure_ascii=True)[1:-1],
        json.dumps(text, ensure_ascii=False)[1:-1],
    ]


def b64_form(uuid, password):
    return base64.b64encode((uuid + ":" + password).encode("utf-8")).decode("ascii")


def secret_forms(extra=None):
    forms = {
        HOST,
        HOST.lower(),
        HOST.upper(),
        UUID,
        UUID.lower(),
        UUID.upper(),
        PASSWORD,
    }
    forms.update(percent_variants(PASSWORD))
    forms.update(json_variants(PASSWORD))
    forms.add(b64_form(UUID, PASSWORD))
    forms.update(percent_variants(UUID))
    forms.update(json_variants(UUID))
    forms.add(b64_form(UUID, PASSWORD).upper())
    if extra:
        forms.update(extra)
    return {form for form in forms if form}


class CheckSecretsTest(unittest.TestCase):
    def setUp(self):
        SCRATCH.mkdir(parents=True, exist_ok=True)
        self.root = Path(tempfile.mkdtemp(prefix="test_", dir=SCRATCH))
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.config_path = self.root / "config.json"
        self.default_config = {
            "base_url": f"https://{HOST}/jellyfin",
            "uuid": UUID,
            "password": PASSWORD,
        }
        self.write_config(self.default_config)
        self._git("init", "-q")
        self._git("config", "user.email", "test@example.invalid")
        self._git("config", "user.name", "Test User")
        self._git("config", "commit.gpgsign", "false")
        self._write("base.txt", "clean base\n")
        self._git("add", "base.txt")
        self._git("commit", "-q", "-m", "base commit")
        self.base = self.rev("HEAD")

    def tearDown(self):
        def on_remove_error(func, path, exc_info):
            try:
                os.chmod(path, stat.S_IWRITE | stat.S_IREAD)
                func(path)
            except OSError:
                pass

        try:
            shutil.rmtree(self.root, onexc=on_remove_error)
        except OSError:
            pass

    # -- helpers ---------------------------------------------------------
    def _git(self, *args, check=True):
        proc = subprocess.run(
            ["git", *args],
            cwd=self.repo,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
        if check and proc.returncode != 0:
            raise AssertionError(
                f"git failed: {args!r}: {proc.stderr.decode('utf-8', 'replace')}"
            )
        return proc.stdout

    def rev(self, ref):
        return self._git("rev-parse", ref).decode("ascii").strip()

    def _write(self, rel, text):
        path = self.repo / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(text, str):
            data = text.encode("utf-8")
        else:
            data = text
        path.write_bytes(data)

    def write_config(self, cfg, bom=False, raw=None):
        if raw is None:
            data = json.dumps(cfg).encode("utf-8")
        elif isinstance(raw, str):
            data = raw.encode("utf-8")
        else:
            data = raw
        if bom:
            data = b"\xef\xbb\xbf" + data
        self.config_path.write_bytes(data)

    def commit_all(self, message, message_file=None):
        self._git("add", "-A")
        if message_file is not None:
            msg_path = self.root / "commit_msg.txt"
            msg_path.write_bytes(message_file.encode("utf-8"))
            self._git("commit", "-q", "--allow-empty", "-F", str(msg_path))
        else:
            self._git("commit", "-q", "--allow-empty", "-m", message)
        return self.rev("HEAD")

    def run_script(self, range_arg, config_path=None, cwd=None, extra_forms=None):
        cmd = [
            sys.executable,
            str(SCRIPT),
            "--config",
            str(config_path or self.config_path),
        ]
        if range_arg is not None:
            cmd.extend(["--range", range_arg])
        proc = subprocess.run(
            cmd,
            cwd=cwd or self.repo,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        combined = proc.stdout + proc.stderr
        for form in secret_forms(extra_forms):
            self.assertNotIn(
                form,
                combined,
                f"secret form leaked in output (length {len(form)})",
            )
        return proc

    # -- tests -----------------------------------------------------------
    def test_clean_range_gives_zero(self):
        self.write_config(self.default_config, bom=True)
        self._write("clean.txt", "nothing secret here\n")
        self.commit_all("clean change")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("searched: 1 commits, 1 files", out)
        self.assertIn("address: 0", out)
        self.assertIn("uuid: 0", out)
        self.assertIn("password: 0", out)
        self.assertIn("tmdb key: not in config", out)
        self.assertIn("address in the app's public list: 0", out)
        self.assertIn("RESULT: clean", out)
        self.assertNotIn("WHERE", out)

    def test_each_needle_in_file(self):
        # Host and uuid uppercase prove case-insensitive matching.
        self._write(
            "leak.txt",
            f"host={HOST.upper()}\nuuid={UUID.upper()}\npassword={PASSWORD}\n",
        )
        self.commit_all("add leak file")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 1", out)
        self.assertIn("uuid: 1", out)
        self.assertIn("password: 1", out)
        self.assertIn("RESULT: FOUND 3", out)
        self.assertIn("WHERE ", out)
        self.assertIn("leak.txt: 1", out)

    def test_each_needle_in_commit_message(self):
        msg = f"notes {HOST} {UUID} {PASSWORD} end\n"
        head = self.commit_all("unused", message_file=msg)
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 1", out)
        self.assertIn("uuid: 1", out)
        self.assertIn("password: 1", out)
        self.assertIn(f"WHERE {head[:7]} commit: 1", out)
        self.assertIn("RESULT: FOUND 3", out)

    def test_file_added_then_deleted(self):
        self._write(
            "temp/secret.txt",
            f"{HOST} {UUID} {PASSWORD}\n",
        )
        self.commit_all("add then delete candidate")
        self._git("rm", "-q", "temp/secret.txt")
        self.commit_all("delete it")
        self.assertFalse((self.repo / "temp" / "secret.txt").exists())
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 1", out)
        self.assertIn("uuid: 1", out)
        self.assertIn("password: 1", out)
        self.assertIn("temp/secret.txt: 1", out)
        self.assertIn("RESULT: FOUND 3", out)

    def test_file_name_with_needle_is_hidden(self):
        filename = f"dir/prefix_{HOST}_suffix.txt"
        self._write(filename, "clean content\n")
        self.commit_all("name has host")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 1", out)
        self.assertIn("<path hidden>", out)
        self.assertNotIn("prefix_", out)
        self.assertNotIn("suffix", out)
        self.assertIn("RESULT: FOUND 1", out)

    def test_encoded_forms(self):
        forms = []
        for form in [
            PASSWORD,
            quote(PASSWORD, safe=""),
            "".join(
                part.lower() if part.startswith("%") else part
                for part in _split_percent(quote(PASSWORD, safe=""))
            ),
            json_variants(PASSWORD)[0],
            json_variants(PASSWORD)[1],
            b64_form(UUID, PASSWORD),
        ]:
            if form not in forms:
                forms.append(form)
        for idx, form in enumerate(forms):
            self._write(f"encoded_{idx}.txt", form + "\n")
        self.commit_all("encoded forms")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn(f"password: {len(forms)}", out)
        self.assertIn("uuid: 0", out)
        self.assertIn("address: 0", out)
        self.assertIn(f"RESULT: FOUND {len(forms)}", out)

    def test_public_list_counted_apart(self):
        ui = (
            "pub const PUBLIC_INSTANCES: &[(&str, &str)] = &[\n"
            f'    ("Test", "https://{HOST}/jellyfin"),\n'
            "];\n"
        )
        self._write("src/ui.rs", ui)
        self.commit_all("public list only")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 0", out)
        self.assertIn("address in the app's public list: 1", out)
        self.assertIn("RESULT: clean", out)

    def test_public_list_elsewhere_in_ui_is_found(self):
        ui = (
            "pub const PUBLIC_INSTANCES: &[(&str, &str)] = &[\n"
            f'    ("Test", "https://{HOST}/jellyfin"),\n'
            "];\n"
            f'fn other() -> &\'static str {{ "{HOST}" }}\n'
        )
        self._write("src/ui.rs", ui)
        self.commit_all("public list plus other use")
        proc = self.run_script(f"{self.base}..HEAD")
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("address: 1", out)
        self.assertIn("address in the app's public list: 1", out)
        self.assertIn("src/ui.rs: 1", out)
        self.assertIn("RESULT: FOUND 1", out)

    def test_tmdb_key_found(self):
        tmdb_value = "tmdbINVENTEDkey12345"
        cfg = dict(self.default_config)
        cfg["tmdb_api_key"] = tmdb_value
        self.write_config(cfg)
        self._write("tmdb.txt", f"key={tmdb_value}\n")
        self.commit_all("tmdb key")
        proc = self.run_script(
            f"{self.base}..HEAD", extra_forms=[tmdb_value]
        )
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        out = proc.stdout
        self.assertIn("tmdb key: 1", out)
        self.assertIn("RESULT: FOUND 1", out)

    def test_exit_two_config_and_range_errors(self):
        self._write("clean.txt", "clean\n")
        self.commit_all("clean change")
        good_range = f"{self.base}..HEAD"

        # Missing config file.
        proc = self.run_script(good_range, config_path=self.root / "missing.json")
        self.assertEqual(proc.returncode, 2)

        # Invalid JSON containing the real-looking invented values.
        broken = json.dumps(self.default_config)[:-3]
        self.write_config(None, raw=broken)
        proc = self.run_script(good_range)
        self.assertEqual(proc.returncode, 2)

        cases = []
        cfg = dict(self.default_config)
        cfg.pop("base_url")
        cases.append(("base_url absent", cfg))
        cfg = dict(self.default_config)
        cfg["base_url"] = ""
        cases.append(("base_url empty", cfg))
        cfg = dict(self.default_config)
        cfg["base_url"] = "https://x.y"
        cases.append(("host too short", cfg))
        cfg = dict(self.default_config)
        cfg.pop("uuid")
        cases.append(("uuid absent", cfg))
        cfg = dict(self.default_config)
        cfg["uuid"] = ""
        cases.append(("uuid empty", cfg))
        cfg = dict(self.default_config)
        cfg["uuid"] = "abc"
        cases.append(("uuid short", cfg))
        cfg = dict(self.default_config)
        cfg.pop("password")
        cases.append(("password absent", cfg))
        cfg = dict(self.default_config)
        cfg["password"] = ""
        cases.append(("password empty", cfg))
        cfg = dict(self.default_config)
        cfg["password"] = "abc"
        cases.append(("password short", cfg))

        for name, bad_cfg in cases:
            with self.subTest(name=name):
                self.write_config(bad_cfg)
                proc = self.run_script(good_range)
                self.assertEqual(proc.returncode, 2, name)

        # Valid config again for git/range failures.
        self.write_config(self.default_config)
        proc = self.run_script("no-such-ref..HEAD")
        self.assertEqual(proc.returncode, 2)

        proc = self.run_script(f"{self.base}..{self.base}")
        self.assertEqual(proc.returncode, 2)

        not_repo = self.root / "not_a_repo"
        not_repo.mkdir()
        proc = self.run_script(good_range, cwd=not_repo)
        self.assertEqual(proc.returncode, 2)

    def test_run_from_subdirectory(self):
        self._write("sub/leak.txt", HOST + "\n")
        self.commit_all("subdir leak")
        proc = self.run_script(
            f"{self.base}..HEAD", cwd=self.repo / "sub"
        )
        self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
        self.assertIn("address: 1", proc.stdout)
        self.assertIn("sub/leak.txt: 1", proc.stdout)


if __name__ == "__main__":
    unittest.main()
