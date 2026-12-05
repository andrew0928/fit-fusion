"""M6 public CLI acceptance. Each case gets its own inbox, HOME and archive."""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import pty
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
FIXTURES = ROOT / "src/tools/tests/fixtures"
DATE = "2024-01-09"


class ArchiveWorkflow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        for project in ("inspector", "query-files", "pair-merge", "archive"):
            manifest = ROOT / "src/rust" / project / "Cargo.toml"
            build = subprocess.check_output(["cargo", "build", "--locked", "--manifest-path",
                                             str(manifest), "--message-format=json"], cwd=ROOT, text=True)
            for line in build.splitlines():
                msg = json.loads(line)
                if msg.get("executable") and msg["target"]["name"] == "fit-archive":
                    cls.cli = Path(msg["executable"])
        cls.inspector = cls.cli.with_name("fit-inspector")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        self.output = self.home / "archive"
        self.output.mkdir()
        self.source = self.home / "inbox"
        self.source.mkdir()
        self.primary = self.source / "primary.fit"
        shutil.copyfile(FIXTURES / "scenarios/rider-gps.fit", self.primary)
        shutil.copyfile(FIXTURES / "scenarios/cirqa-sensors.fit", self.source / "band.fit")
        self.config_file = self.home / ".fit-fusion/config.yaml"
        self.config_file.parent.mkdir()
        self.configure()
        self.counts = self.output / "counters.yaml"
        self.places = [
            dict(id="b", name="第二峰", latitude=0, longitude=0, radius_m=100, count=147),
            dict(id="a", name="第一峰", latitude=0, longitude=0, radius_m=100, count=49),
        ]
        self.counts.write_text(json.dumps({"places": self.places}, ensure_ascii=False))
        self.env = dict(os.environ, HOME=str(self.home), PATH=str(self.cli.parent))

    def configure(self, **options):
        settings = {"root": str(self.output), "sources": [
            {"kind": "garmin", "dir": str(self.source), "streams": ["record.heart_rate"]}]}
        settings.update(options)
        self.config_file.write_text(json.dumps({"version": 1, "tools": {
            "fit-archive": settings, "fit-query-files": {"dir": str(self.source)}}}))

    def invoke(self, *args, code=0):
        p = subprocess.run([self.cli, *args], env=self.env, capture_output=True, text=True, cwd=self.home)
        self.assertEqual(p.returncode, code, (args, p.stdout, p.stderr))
        return p.stdout

    def query(self, *args, code=0):
        return json.loads(self.invoke(*args, "--offline", "--json", code=code))

    def preview(self):
        return self.query("plan", "--date", DATE)["rides"][0]["plan"]

    def test_symlinked_entry_uses_packaged_inspector(self):
        linked_bin = self.home / "bin"
        linked_bin.mkdir()
        entry = linked_bin / "fit-archive"
        entry.symlink_to(self.cli)
        (linked_bin / "fit-inspector").symlink_to("/usr/bin/false")
        self.cli = entry
        self.env["PATH"] = str(linked_bin)
        self.assertEqual(self.preview()["places"][0]["count"], 148)

    def test_guides_and_syntax_need_no_config(self):
        self.config_file.unlink()
        index = self.invoke("--skill")
        self.assertEqual(index, self.invoke("--skill", "index"))
        for topic in ("workflow", "config", "recovery", "author"):
            self.assertIn("--skill " + topic, index)
            self.assertTrue(self.invoke("--skill", topic).strip())
        for args in (["--help"], ["plan", "--help"], ["run", "--help"], ["--version"]):
            self.assertIn("fit-archive", self.invoke(*args))
        self.invoke("--skill", "bad", code=2)
        self.invoke("run", "--confirm", "bad", code=2)
        self.invoke("plan", "--date", "2024-02-30", code=2)

    def test_places_stdin_file_missing_points_and_invalid_inputs(self):
        inputs = {"places": self.places}
        defs = self.home / "places.json"
        defs.write_text(json.dumps(inputs))
        def inspect(file, stdin=False, code=0):
            p = subprocess.run([self.inspector, "places", file, "--definitions", "-" if stdin else defs],
                               input=json.dumps(inputs), text=True, capture_output=True)
            self.assertEqual(p.returncode, code, p.stderr)
            return json.loads(p.stdout) if p.stdout else None
        result = inspect(self.primary)
        self.assertEqual(result, inspect(self.primary, stdin=True))
        self.assertEqual(result["valid_gps_points"], 5)
        self.assertEqual(set(result["matched_ids"]), {"a", "b"})
        self.assertEqual(inspect(FIXTURES / "activities/rider.fit")["valid_gps_points"], 0)
        inputs["places"] = [dict(self.places[0], latitude=25)]
        self.assertEqual(inspect(self.primary, True)["matched_ids"], [])
        inputs["places"] *= 2
        inspect(self.primary, True, 1)
        self.primary.write_bytes(self.primary.read_bytes()[:-1])
        inspect(self.primary, code=1)

    def test_confirm_concurrently_only_counts_once_and_recovers_existing_path(self):
        before = self.counts.read_bytes()
        plan = self.preview()
        self.assertEqual(self.counts.read_bytes(), before)
        self.assertEqual([v["count"] for v in plan["places"]], [148, 50])
        self.assertIn("第二峰-148", plan["suggested_name"])
        def confirm(_):
            return self.query("run", "--confirm", plan["proposal"], "--name", "my-ride.fit")["rides"][0]
        with concurrent.futures.ThreadPoolExecutor(2) as executor:
            rows = list(executor.map(confirm, range(2)))
        self.assertEqual(sorted(r["status"] for r in rows), ["already_archived", "archived"])
        self.assertEqual(rows[0]["path"], rows[1]["path"])
        final = Path(rows[0]["path"])
        record = json.loads((final.parent / "ride.json").read_text())
        self.assertEqual(record["sha256"], hashlib.sha256(final.read_bytes()).hexdigest())
        self.assertEqual(record["places"], plan["places"])
        self.assertEqual((final.parent / "sources/bryton/primary.fit").read_bytes(), self.primary.read_bytes())
        self.primary.unlink()
        self.assertEqual(self.query("run", "--confirm", plan["proposal"])["rides"][0]["path"], str(final))

    def test_resume_interrupted_commit_before_and_after_counter_write(self):
        original = self.counts.read_bytes()
        plan = self.preview()
        final = Path(self.query("run", "--confirm", plan["proposal"])["rides"][0]["path"])
        after = self.counts.read_text()
        stage = self.output / ".ride-interrupted"
        final.parent.rename(stage)
        self.counts.write_bytes(original)
        journal = self.output / ".pending-ride.json"
        pending = dict(stage=stage.name, destination=str(final.parent.relative_to(self.output)),
                       id=plan["bryton"]["id"], before=hashlib.sha256(original).hexdigest(), after_yaml=after)
        for _ in range(2):
            journal.write_text(json.dumps(pending))
            self.query("plan", "--date", DATE, code=3)
            self.assertEqual(self.query("run", "--confirm", plan["proposal"])["rides"][0]["status"], "already_archived")
            self.assertTrue(final.is_file())
            self.assertFalse(journal.exists())
            self.assertEqual(self.counts.read_text(), after)

    def test_cancel_stale_missing_sources_and_failed_merge_preserve_counts(self):
        initial = self.counts.read_bytes()
        plan = self.preview()
        master, slave = pty.openpty()
        try:
            with subprocess.Popen([self.cli, "run", "--date", DATE, "--offline", "--json"],
                                  stdin=slave, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=self.env) as child:
                os.write(master, b"/skip\n")
                out, err = child.communicate(timeout=20)
                self.assertEqual(child.returncode, 0, err)
                self.assertEqual(json.loads(out)["rides"][0]["status"], "skipped")
        finally:
            os.close(master)
            os.close(slave)
        self.assertEqual(self.counts.read_bytes(), initial)
        self.places.reverse()
        self.counts.write_text(json.dumps({"places": self.places}))
        self.assertIn("proposal changed", self.query("run", "--confirm", plan["proposal"], code=3)["message"])
        self.configure(sources=[dict(kind="garmin", dir=str(self.source), streams=["record.power"])])
        bad = self.preview()
        before = self.counts.read_bytes()
        self.query("run", "--confirm", bad["proposal"], code=3)
        self.assertEqual(self.counts.read_bytes(), before)
        self.assertEqual(list(self.output.glob("*/*/ride.json")), [])
        (self.source / "band.fit").unlink()
        blocked = self.query("plan", "--date", DATE, code=3)["rides"][0]
        self.assertIsNone(blocked["plan"]["proposal"])

    def test_ambiguous_candidates_and_offline_garmin_discovery(self):
        shutil.copyfile(FIXTURES / "activities/cirqa.fit", self.source / "second.fit")
        result = self.query("plan", "--date", DATE, code=3)["rides"][0]["plan"]
        self.assertEqual(len(result["sources"][0]["candidates"]), 2)
        self.assertIsNone(result["proposal"])
        self.configure(sources=[dict(kind="garmin", streams=["record.heart_rate"])])
        issues = self.query("plan", "--date", DATE, code=3)["rides"][0]["plan"]["issues"]
        self.assertTrue(any("offline Garmin requires" in issue for issue in issues))

    def test_unknown_baseline_and_manual_name(self):
        self.places[0]["count"] = None
        self.counts.write_text(json.dumps({"places": self.places}))
        self.assertIsNone(self.query("plan", "--date", DATE, code=3)["rides"][0]["plan"]["proposal"])
        self.counts.write_text('places: []\n')
        plan = self.preview()
        self.assertIsNone(plan["suggested_name"])
        self.query("run", "--confirm", plan["proposal"], code=3)
        self.query("run", "--confirm", plan["proposal"], "--name", "../bad", code=3)
        self.assertTrue(Path(self.query("run", "--confirm", plan["proposal"], "--name", "trip")["rides"][0]["path"]).is_file())
        self.assertEqual(self.counts.read_text(), 'places: []\n')


if __name__ == "__main__":
    unittest.main()
