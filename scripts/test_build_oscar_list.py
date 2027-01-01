#!/usr/bin/env python3
"""Offline tests for scripts/build_oscar_list.py with a fake query function."""

import contextlib
import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import parse_qs

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SCRIPT_DIR = Path(__file__).resolve().parent
SCRATCH = PROJECT_ROOT / ".run" / "2.7" / "t10" / "c2"
REAL_OUTPUT = PROJECT_ROOT / "assets" / "oscars.txt"
REAL_FIXES = PROJECT_ROOT / "scripts" / "oscar_fixes.txt"

sys.path.insert(0, str(SCRIPT_DIR))
import build_oscar_list as bol  # noqa: E402


def entity(qid):
    return "http://www.wikidata.org/entity/" + qid


def big_sets(winners=1400, nominees=3600):
    won = [f"tt{1000000 + i}" for i in range(winners)]
    nominated = [f"tt{2000000 + i}" for i in range(nominees)]
    return won, nominated


def entries_for(won, nominated):
    entries = {item: "W" for item in won}
    for item in nominated:
        if item not in entries:
            entries[item] = "N"
    return entries


class FakeWikidata:
    def __init__(self, won=(), nominated=(), categories=None, fail_on=None):
        self.won = list(won)
        self.nominated = list(nominated)
        self.categories = (
            list(categories)
            if categories is not None
            else ["Q102427", "Q103360", "Q112243", "Q8610"]
        )
        self.fail_on = fail_on
        self.queries = []

    def __call__(self, query_text):
        self.queries.append(query_text)
        if self.fail_on is not None and self.fail_on(query_text):
            raise bol.QueryError("consultazione fallita")
        if query_text.startswith("SELECT DISTINCT ?c ?l"):
            return [{"c": entity(qid)} for qid in self.categories]
        if query_text.startswith("SELECT DISTINCT ?w WHERE"):
            return []
        if "VALUES ?w" in query_text:
            return []
        if "SELECT ?f ?i ?c" in query_text:
            if "pq:P1686 ?f" in query_text:
                return []
            if "p:P166" in query_text:
                items = self.won
            elif "p:P1411" in query_text:
                items = self.nominated
            else:
                return []
            return [
                {"f": entity("Q1"), "i": item, "c": entity("Q2")}
                for item in items
            ]
        raise AssertionError("unexpected query: " + query_text[:80])


class FakeResponse:
    def __init__(self, payload):
        self.payload = payload

    def read(self):
        return self.payload

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False


class FakeOpener:
    def __init__(self, outcomes):
        self.outcomes = list(outcomes)
        self.calls = []
        self.requests = []

    def __call__(self, request, timeout=None):
        self.calls.append((request, timeout))
        self.requests.append(request)
        outcome = self.outcomes.pop(0)
        if isinstance(outcome, Exception):
            raise outcome
        return FakeResponse(outcome)


def sparql_payload(rows):
    bindings = [
        {key: {"value": value} for key, value in row.items()} for row in rows
    ]
    return json.dumps({"results": {"bindings": bindings}}).encode("utf-8")


class BuildOscarListTest(unittest.TestCase):
    def setUp(self):
        SCRATCH.mkdir(parents=True, exist_ok=True)
        self.root = Path(tempfile.mkdtemp(prefix="test_", dir=str(SCRATCH)))
        self.output = self.root / "oscars.txt"
        self.fixes = self.root / "oscar_fixes.txt"
        self.write_bytes(self.fixes, b"")

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    # -- helpers ---------------------------------------------------------
    def write_bytes(self, path, data):
        path.write_bytes(data)

    def write_text(self, path, text):
        path.write_bytes(text.encode("utf-8"))

    def run_main(
        self, argv=None, fake=None, date_text="2027-01-01", sleep=None
    ):
        if fake is None:
            won, nominated = big_sets()
            fake = FakeWikidata(won=won, nominated=nominated)
        if sleep is None:
            sleep = lambda seconds: None
        out = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = bol.main(
                list(argv or []),
                fetch=fake,
                sleep=sleep,
                date_text=date_text,
                fixes_path=self.fixes,
                output_path=self.output,
            )
        return code, out.getvalue(), err.getvalue()

    # -- pure functions --------------------------------------------------
    def test_merge_winner_beats_nominee(self):
        entries, applied, redundant = bol.merge(
            ["tt0000001"], ["tt0000001", "tt0000002"], []
        )
        self.assertEqual(entries, {"tt0000001": "W", "tt0000002": "N"})
        self.assertEqual((applied, redundant), (0, 0))

    def test_merge_filters_bad_ids(self):
        entries, _, _ = bol.merge(
            ["tt123", "tt12345678901", "tt0000001"], ["bad"], []
        )
        self.assertEqual(entries, {"tt0000001": "W"})

    def test_merge_each_correction_kind(self):
        won = ["tt0000001", "tt0000002", "tt0000003"]
        nominated = ["tt0000004", "tt0000005"]
        corrections = [
            ("tt0000001", "N"),
            ("tt0000005", "W"),
            ("tt0000006", "W"),
            ("tt0000007", "N"),
            ("tt0000002", "-"),
            ("tt0000004", "-"),
        ]
        entries, applied, redundant = bol.merge(won, nominated, corrections)
        self.assertEqual(
            entries,
            {
                "tt0000001": "N",
                "tt0000003": "W",
                "tt0000005": "W",
                "tt0000006": "W",
                "tt0000007": "N",
            },
        )
        self.assertEqual((applied, redundant), (6, 0))

    def test_merge_counts_redundant_corrections(self):
        entries, applied, redundant = bol.merge(
            ["tt0000001"],
            ["tt0000002"],
            [
                ("tt0000001", "W"),
                ("tt0000002", "N"),
                ("tt0000003", "-"),
                ("tt0000001", "-"),
                ("tt0000002", "W"),
            ],
        )
        self.assertEqual(entries, {"tt0000002": "W"})
        # The first three corrections were already what Wikidata says; the
        # last two changed the merged result.
        self.assertEqual((applied, redundant), (2, 3))

    def test_render_sorts_by_number_and_shape(self):
        entries = {
            "tt12345678": "N",
            "tt9999999": "W",
            "tt1000000000": "W",
        }
        text = bol.render_text(entries, "2027-01-01")
        self.assertEqual(
            text,
            "# Films that won (W) or were only nominated for (N) an Academy "
            "Award, by IMDb id.\n"
            "# Generated by scripts/build_oscar_list.py from Wikidata (CC0): "
            "never edit by hand.\n"
            "# Read on 2027-01-01.\n"
            "tt9999999 W\n"
            "tt12345678 N\n"
            "tt1000000000 W\n",
        )
        self.assertNotIn("\r", text)
        text.encode("ascii")
        self.assertTrue(text.endswith("\n"))

    def test_render_and_parse_round_trip(self):
        entries = {
            "tt0000002": "N",
            "tt0000001": "W",
            "tt12345678": "N",
        }
        text = bol.render_text(entries, "2027-01-01")
        self.assertEqual(bol.parse_list_text(text), entries)
        self.assertEqual(
            bol.render_text(bol.parse_list_text(text), "2027-01-01"), text
        )

    def test_date_only_change_is_equal(self):
        entries = {"tt0000001": "W"}
        old = bol.render_text(entries, "2026-12-31")
        new = bol.render_text(entries, "2027-01-01")
        self.assertTrue(bol.same_ignoring_date(old, new))
        changed = bol.render_text({"tt0000001": "N"}, "2027-01-01")
        self.assertFalse(bol.same_ignoring_date(old, changed))

    # -- main with fake query --------------------------------------------
    def test_date_only_change_leaves_file_alone(self):
        won, nominated = big_sets()
        entries = entries_for(won, nominated)
        old = bol.render_text(entries, "2026-12-31").encode("ascii")
        self.write_bytes(self.output, old)
        fake = FakeWikidata(won=won, nominated=nominated)
        code, out, err = self.run_main(date_text="2027-01-01", fake=fake)
        self.assertEqual(code, 0, err)
        self.assertEqual(self.output.read_bytes(), old)
        self.assertIn("nessuna modifica", out)
        code, out, err = self.run_main(
            ["--check"], date_text="2027-01-01", fake=fake
        )
        self.assertEqual(code, 0, err)
        self.assertEqual(self.output.read_bytes(), old)
        self.assertIn("controllo: il file è uguale", out)

    def test_check_exit_codes_and_summary(self):
        won, nominated = big_sets()
        fake = FakeWikidata(won=won, nominated=nominated)
        self.write_text(
            self.fixes,
            "tt1000000 N  # winner changed to nominee\n"
            "tt2000000 N  # already a nominee on Wikidata\n",
        )
        code, out, err = self.run_main(["--check"], fake=fake)
        self.assertEqual(code, 1, err)
        self.assertFalse(self.output.exists())
        self.assertIn("vincitori: 1399", out)
        self.assertIn("candidati: 3601", out)
        self.assertIn("correzioni applicate: 1", out)
        self.assertIn("correzioni già come Wikidata (da rimuovere): 1", out)
        self.assertIn("aggiunti: 5000", out)
        self.assertIn("controllo: il file cambierebbe", out)

        code, out, err = self.run_main([], fake=fake)
        self.assertEqual(code, 0, err)
        self.assertTrue(self.output.exists())
        self.assertIn("scritto ", out)
        entries = bol.parse_list_text(
            self.output.read_bytes().decode("ascii")
        )
        self.assertEqual(entries["tt1000000"], "N")
        self.assertEqual(entries["tt2000000"], "N")

        code, out, err = self.run_main(["--check"], fake=fake)
        self.assertEqual(code, 0, err)
        self.assertIn("controllo: il file è uguale", out)
        self.assertIn("aggiunti: 0", out)
        self.assertIn("rimossi: 0", out)
        self.assertIn("cambiati: 0", out)

    def test_unknown_argument_refused(self):
        code, out, err = self.run_main(["--bogus"])
        self.assertEqual(code, 2)
        self.assertIn("argomento non riconosciuto", err)

    def test_diff_counts_and_caps(self):
        won, nominated = big_sets()
        entries = entries_for(won, nominated)
        old = dict(entries)
        for item in won[:25]:
            del old[item]
        for i in range(3):
            old[f"tt300000{i}"] = "W"
        old[won[100]] = "N"
        old[nominated[100]] = "W"
        self.write_text(self.output, bol.render_text(old, "2026-12-31"))
        fake = FakeWikidata(won=won, nominated=nominated)
        code, out, err = self.run_main(["--check"], fake=fake)
        self.assertEqual(code, 1, err)
        self.assertIn("aggiunti: 25", out)
        self.assertIn("rimossi: 3", out)
        self.assertIn("cambiati: 2", out)
        self.assertEqual(
            sum(1 for line in out.splitlines() if line.startswith("  + ")),
            20,
        )
        self.assertEqual(
            sum(1 for line in out.splitlines() if line.startswith("  - ")), 3
        )
        self.assertEqual(
            sum(1 for line in out.splitlines() if line.startswith("  ~ ")), 2
        )

    def test_refusal_under_minimum_leaves_file_untouched(self):
        sentinel = b"sentinel\n"
        cases = [
            ("too few winners", 1299, 3500),
            ("too few nominees", 1300, 3499),
            ("both too few", 10, 10),
        ]
        for name, winners, nominees in cases:
            with self.subTest(name=name):
                self.write_bytes(self.output, sentinel)
                won, nominated = big_sets(winners, nominees)
                fake = FakeWikidata(won=won, nominated=nominated)
                code, out, err = self.run_main(fake=fake)
                self.assertEqual(code, 2)
                self.assertEqual(self.output.read_bytes(), sentinel)
                self.assertIn("troppo corta", err)

    def test_failed_query_writes_nothing(self):
        sentinel = b"sentinel\n"
        self.write_bytes(self.output, sentinel)
        fake = FakeWikidata(
            won=[],
            nominated=[],
            fail_on=lambda query: (
                "SELECT ?f ?i ?c" in query and "p:P1411" in query
            ),
        )
        code, out, err = self.run_main(fake=fake)
        self.assertEqual(code, 2)
        self.assertEqual(self.output.read_bytes(), sentinel)
        self.assertIn("fallita", err)

        self.output.unlink()
        code, out, err = self.run_main(fake=fake)
        self.assertEqual(code, 2)
        self.assertFalse(self.output.exists())

    def test_bad_corrections_line_stops_before_network(self):
        bad_lines = [
            "not a correction",
            "tt12345 W",
            "tt0000001 X",
            "tt0000001",
            "tt0000001 W trailing words",
        ]
        for bad in bad_lines:
            with self.subTest(line=bad):
                self.write_text(self.fixes, "tt0000002 N\n" + bad + "\n")
                self.write_bytes(self.output, b"sentinel\n")
                fake = FakeWikidata()
                code, out, err = self.run_main(fake=fake)
                self.assertEqual(code, 2)
                self.assertEqual(fake.queries, [])
                self.assertEqual(self.output.read_bytes(), b"sentinel\n")
                self.assertIn("riga di correzione non leggibile", err)

    def test_network_retry_with_retry_after(self):
        opener = FakeOpener(
            [
                HTTPError(
                    bol.SPARQL_ENDPOINT,
                    429,
                    "Too Many Requests",
                    {"Retry-After": "7"},
                    None,
                ),
                sparql_payload([{"i": "tt1234567"}]),
            ]
        )
        sleeps = []
        rows = bol.query_wikidata(
            "SELECT ?i WHERE { ?x ?p ?i }",
            opener=opener,
            sleep=sleeps.append,
        )
        self.assertEqual(rows, [{"i": "tt1234567"}])
        self.assertEqual(sleeps, [7])
        self.assertEqual(len(opener.calls), 2)
        request, timeout = opener.calls[0]
        self.assertEqual(timeout, 90)
        self.assertEqual(request.full_url, bol.SPARQL_ENDPOINT)
        self.assertEqual(request.get_method(), "POST")
        headers = {k.lower(): v for k, v in request.header_items()}
        self.assertEqual(
            headers["user-agent"],
            "poster-awards-list/1.0 (offline list builder)",
        )
        self.assertEqual(
            headers["accept"], "application/sparql-results+json"
        )
        body = parse_qs(request.data.decode("utf-8"))
        self.assertEqual(body["query"][0], "SELECT ?i WHERE { ?x ?p ?i }")

    def test_network_retry_defaults_and_timeout(self):
        opener = FakeOpener(
            [
                HTTPError(
                    bol.SPARQL_ENDPOINT, 503, "Service Unavailable", {}, None
                ),
                TimeoutError("timed out"),
                sparql_payload([{"i": "tt0000001"}]),
            ]
        )
        sleeps = []
        rows = bol.query_wikidata(
            "SELECT ?i WHERE { ?x ?p ?i }",
            opener=opener,
            sleep=sleeps.append,
        )
        self.assertEqual(rows, [{"i": "tt0000001"}])
        self.assertEqual(sleeps, [15, 30])
        self.assertEqual(len(opener.calls), 3)

    def test_network_gives_up_after_four_tries(self):
        outcomes = [
            HTTPError(
                bol.SPARQL_ENDPOINT, 500, "Internal Server Error", {}, None
            )
            for _ in range(4)
        ]
        opener = FakeOpener(outcomes)
        sleeps = []
        with self.assertRaises(bol.QueryError):
            bol.query_wikidata(
                "SELECT ?i WHERE { ?x ?p ?i }",
                opener=opener,
                sleep=sleeps.append,
            )
        self.assertEqual(sleeps, [15, 30, 60])
        self.assertEqual(len(opener.calls), 4)

    def test_song_routes_add_films_and_pace_queries(self):
        def fetch(query):
            if query.startswith("SELECT DISTINCT ?c ?l"):
                return [
                    {"c": entity(qid)}
                    for qid in ("Q102427", "Q103360", "Q112243")
                ]
            if query.startswith("SELECT DISTINCT ?w WHERE"):
                if "p:P166" in query:
                    return [{"w": entity("Q700")}]
                if "p:P1411" in query:
                    return [{"w": entity("Q701")}]
            if "VALUES ?w { wd:Q700 }" in query:
                if "wdt:P1441 ?f" in query:
                    return [{"w": entity("Q700"), "i": "tt0000010"}]
                if "wdt:P406 ?a" in query:
                    return [{"w": entity("Q700"), "i": "tt0000011"}]
                return []
            if "VALUES ?w { wd:Q701 }" in query:
                if "wdt:P9899 ?f" in query or "wdt:P406 ?a" in query:
                    return [{"w": entity("Q701"), "i": "tt0000012"}]
                return []
            if "SELECT ?f ?i ?c" in query:
                return []
            raise AssertionError("unexpected query: " + query[:80])

        sleeps = []
        won, nominated = bol.collect_awards(fetch, sleeps.append)
        self.assertEqual(won, {"tt0000010", "tt0000011"})
        self.assertEqual(nominated, {"tt0000012"})
        self.assertEqual(sleeps, [1] * 10)

    def test_missing_required_category_refused(self):
        self.write_bytes(self.output, b"sentinel\n")
        fake = FakeWikidata(
            won=[], nominated=[], categories=["Q102427", "Q103360"]
        )
        code, out, err = self.run_main(fake=fake)
        self.assertEqual(code, 2)
        self.assertEqual(self.output.read_bytes(), b"sentinel\n")
        self.assertIn("Q112243", err)

    # -- real data -------------------------------------------------------
    def test_real_files_respect_every_correction(self):
        entries = bol.parse_list_text(
            REAL_OUTPUT.read_bytes().decode("ascii")
        )
        corrections = bol.parse_corrections(
            REAL_FIXES.read_text(encoding="utf-8")
        )
        self.assertTrue(corrections)
        for item, code in corrections:
            with self.subTest(id=item, code=code):
                if code == "-":
                    self.assertNotIn(item, entries)
                else:
                    self.assertEqual(entries.get(item), code)


if __name__ == "__main__":
    unittest.main()
