"""M6 public CLI acceptance. Each case gets its own inbox, HOME and archive."""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import pty
import shutil
import subprocess
import sys
import struct
from datetime import datetime, timezone
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "src/python"))
from fit_fusion.wire import crc16
from fit_samples import fit_member, message_definition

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
        for topic in ("workflow", "config", "recovery", "backup", "author"):
            self.assertIn("--skill " + topic, index)
            self.assertTrue(self.invoke("--skill", topic).strip())
        for args in (["--help"], ["plan", "--help"], ["run", "--help"], ["backup", "--help"], ["--version"]):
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
        self.assertFalse((self.output / "place-visits.jsonl").exists())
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
        ledger = self.output / "place-visits.jsonl"
        entries = [json.loads(line) for line in ledger.read_text().splitlines()]
        self.assertEqual([e["place_name"] for e in entries], ["第二峰", "第一峰"])
        for e in entries:
            self.assertEqual((e["source"], e["activity_id"], e["date"]), ("archive", record["bryton_id"], DATE))
            self.assertEqual(self.output/e["ride_path"], final.parent/"ride.json")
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

    def test_recover_partially_appended_jsonl_and_preserve_manual_edits(self):
        self.places[0]["display_name"] = "第二峰遊客中心"
        self.counts.write_text(json.dumps({"places": self.places}))
        ledger = self.output / "place-visits.jsonl"
        old = json.dumps(dict(place_id="b", place_name="舊名稱", date=DATE, count=130,
                              source="strava", activity_id="123", title="手改\n標題",
                              note="保留"), ensure_ascii=False).encode()
        ledger.write_bytes(old)  # A manually edited final line, without a terminal newline.
        before = self.counts.read_bytes()
        plan = self.preview()
        self.assertEqual(plan["places"][0]["count"], 130)
        final = Path(self.query("run", "--confirm", plan["proposal"])["rides"][0]["path"])
        after = ledger.read_bytes()
        self.assertTrue(after.startswith(old+b"\n"))
        self.assertEqual(json.loads(after.splitlines()[1])["place_name"], "第二峰遊客中心")
        next_counts = self.counts.read_text()
        self.assertIn("count: 147", next_counts)  # Reusing a past visit cannot lower the baseline.
        pending = dict(stage=".ride-interrupted", destination=str(final.parent.relative_to(self.output)),
                       id=plan["bryton"]["id"], before=hashlib.sha256(before).hexdigest(), after_yaml=next_counts,
                       visits=dict(offset=len(old),before=hashlib.sha256(old).hexdigest(),text=after[len(old):].decode()))
        journal = self.output / ".pending-ride.json"
        for cut in (0, 32, len(after)-len(old)):
            ledger.write_bytes(after[:len(old)+cut])
            self.counts.write_bytes(before)
            journal.write_text(json.dumps(pending))
            self.assertEqual(self.query("run","--confirm",plan["proposal"])["rides"][0]["status"], "already_archived")
            self.assertEqual(ledger.read_bytes(), after)
            self.assertEqual(self.counts.read_text(), next_counts)

    def test_share_visits_with_a_legacy_receipt_on_the_same_date(self):
        self.configure(sources=[])
        plan = self.preview()
        final = Path(self.query("run","--confirm",plan["proposal"])["rides"][0]["path"])
        receipt = final.parent/"ride.json"
        old = json.loads(receipt.read_text())
        for place in old["places"]:
            del place["date"], place["place_name"]
        receipt.write_text(json.dumps(old))
        (self.output/"place-visits.jsonl").unlink()
        different = bytearray(self.primary.read_bytes())
        different[2] ^= 1
        different[12:14] = crc16(different[:12]).to_bytes(2,"little")
        different[-2:] = crc16(different[:-2]).to_bytes(2,"little")
        self.primary.write_bytes(different)
        second = self.preview()
        self.assertEqual([v["count"] for v in second["places"]], [148,50])
        self.assertTrue(second["suggested_name"].endswith("-148-2.fit"))
        self.query("run","--confirm",second["proposal"])
        self.assertEqual(len((self.output/"place-visits.jsonl").read_text().splitlines()),2)

    def test_midnight_only_counts_dates_with_actual_samples(self):
        self.configure(sources=[])
        t = int(datetime(2024,1,9,15,59,59,tzinfo=timezone.utc).timestamp()) - 631065600
        body = message_definition(0,0,[(0,1,0),(1,2,0x84),(2,2,0x84)])
        body += struct.pack("<BBHH",0,4,267,2205)
        body += message_definition(1,20,[(253,4,0x86),(0,4,0x85),(1,4,0x85)])
        body += struct.pack("<BIii",1,t,0,0) + struct.pack("<BIii",1,t+2,0,0)
        body += message_definition(2,18,[(253,4,0x86),(2,4,0x86),(5,1,0),(7,4,0x86)])
        body += struct.pack("<BIIBI",2,t+2,t,2,2000)
        self.primary.write_bytes(fit_member(body))
        plan = self.preview()
        self.assertEqual([(v["date"],v["count"]) for v in plan["places"][:2]],
                         [(DATE,148),("2024-01-10",149)])
        self.query("run","--confirm",plan["proposal"])
        rows = (self.output/"place-visits.jsonl").read_text().splitlines()
        self.assertEqual(len(rows),4)
        self.assertIn("count: 149",self.counts.read_text())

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

    def test_backup_flags_and_legacy_manual_replay(self):
        backup = self.home / "Backup"
        backup.mkdir()
        self.configure(backup=str(backup))
        plan = self.preview()
        activity_id = plan["bryton"]["id"]
        self.invoke(
            "run", "--backup", "--no-backup", code=2)
        self.invoke("run", "--no-backup", "--delete-source", str(backup), code=2)
        row = self.query("run", "--confirm", plan["proposal"], "--no-backup")["rides"][0]
        self.assertEqual(row["backup"]["status"], "skipped")
        self.assertEqual(list(backup.iterdir()), [])
        receipt = Path(row["path"]).with_name("ride.json")
        data = json.loads(receipt.read_bytes())
        del data["sources"][0]["origin"]   # Original v0.3.0 layout
        receipt.write_text(json.dumps(data))
        before = self.counts.read_bytes(), receipt.read_bytes()
        self.primary.unlink()
        for _ in range(2):
            report = self.query("backup", "--id", activity_id)["rides"][0]["backup"]
            self.assertEqual(report["status"], "local_verified")
            self.assertEqual(hashlib.sha256(Path(report["destination"]).read_bytes()).hexdigest(), activity_id)
        self.assertEqual(before, (self.counts.read_bytes(), receipt.read_bytes()))
        self.query("backup", "--id", "0"*64, code=3)
        archived = receipt.parent / "sources/bryton/primary.fit"
        archived.write_bytes(b"damaged")
        self.assertEqual(self.query("backup", "--id", activity_id, code=3)["rides"][0]["backup"]["stage"],
                         "archive_sha256")

    def test_unsafe_backup_destinations_and_failed_archive(self):
        backup = self.home / "Backup"
        self.configure(backup=str(backup))
        plan = self.preview()
        run = self.query("run", "--confirm", plan["proposal"], "--backup", code=3)["rides"][0]
        self.assertEqual((run["status"], run["backup"]["stage"]), ("archived", "backup_directory"))
        self.assertFalse(backup.exists())
        backup.mkdir()
        (backup / "Bryton Rider 460").symlink_to(self.source, target_is_directory=True)
        original = self.primary.read_bytes()
        self.query("backup", "--id", plan["bryton"]["id"], code=3)
        self.assertEqual(self.primary.read_bytes(), original)
        self.assertTrue((backup / "Bryton Rider 460").is_symlink())
        self.assertNotIn("backup", self.query("run", "--confirm", plan["proposal"])["rides"][0])

    def test_three_rides_one_conflict_manual_replay(self):
        self.three_rides(delete=False)

    @unittest.skipUnless(os.environ.get("FIT_ARCHIVE_TEST_DEVICE"), "requires a mounted disposable test volume")
    def test_three_rides_cleanup_on_device_image(self):
        with tempfile.TemporaryDirectory(dir=os.environ["FIT_ARCHIVE_TEST_DEVICE"]) as isolated:
            self.source = Path(isolated).resolve()
            self.primary = self.source / "primary.fit"
            shutil.copyfile(FIXTURES / "scenarios/rider-gps.fit", self.primary)
            self.three_rides(delete=True)

    def three_rides(self, delete):
        backup = self.home / "Backup"
        model = backup / "Bryton Rider 460"
        model.mkdir(parents=True)
        self.configure(sources=[], backup=str(backup))
        # Change the profile revision while preserving the GPS points and both FIT checksums.
        original = self.primary.read_bytes()
        for n in (1, 2):
            member = bytearray(original)
            member[2] ^= n
            member[12:14] = crc16(member[:12]).to_bytes(2, "little")
            member[-2:] = crc16(member[:-2]).to_bytes(2, "little")
            (self.source / f"extra-{n}.fit").write_bytes(member)
        plans = self.query("plan", "--date", DATE)["rides"]
        names = [Path(p["plan"]["bryton"]["path"]).name for p in plans]
        originals = [(self.source / name).read_bytes() for name in names]
        flags = ["--delete-source", str(backup)] if delete else []
        conflicting = model / names[1]
        conflicting.write_bytes(b"keep existing file")
        master, slave = pty.openpty()
        try:
            with subprocess.Popen([self.cli, "run", "--date", DATE, "--offline", "--json", *flags],
                                  stdin=slave, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=self.env) as child:
                # A accepts archive and retains source, B conflicts before the delete prompt,
                # C accepts archive and retains source.
                os.write(master, b"\n\n\n" if delete else b"\nn\n\n\nn\n")
                out, err = child.communicate(timeout=30)
                self.assertEqual(child.returncode, 3, (out, err))
        finally:
            os.close(master)
            os.close(slave)
        result = json.loads(out)
        self.assertEqual(result["summary"]["archive"], {"archived": 3})
        self.assertEqual([r["backup"]["status"] for r in result["rides"]],
                         ["local_verified", "failed", "local_verified"])
        self.assertEqual(err.count(b"SHA-256 mismatch"), 1)
        self.assertEqual(conflicting.read_bytes(), b"keep existing file")
        self.assertEqual([p["count"] for p in result["rides"][-1]["places"]], [148, 50])
        entries = list(map(json.loads, (self.output/"place-visits.jsonl").read_text().splitlines()))
        self.assertEqual(len(entries),6)
        self.assertEqual(len({r["activity_id"] for r in entries}),3)
        self.assertEqual({r["count"] for r in entries},{148,50})
        self.assertEqual([Path(r["path"]).name for r in result["rides"]],
                         [p["plan"]["suggested_name"] for p in plans])
        for n in (0, 2):
            self.assertEqual((model / names[n]).read_bytes(), originals[n])
            self.assertEqual((self.source / names[n]).exists(), not delete)
        self.assertEqual((self.source / names[1]).read_bytes(), originals[1])
        counts = self.counts.read_bytes()
        conflicting.unlink()
        ride_id = result["rides"][1]["bryton_id"]
        self.assertNotIn("backup", self.query("run", "--id", ride_id)["rides"][0])
        self.assertFalse(conflicting.exists())
        self.query("backup", "--id", ride_id, *flags)
        self.assertEqual(conflicting.read_bytes(), originals[1])
        self.assertEqual((self.source / names[1]).exists(), not delete)
        self.assertEqual(self.counts.read_bytes(), counts)

    @unittest.skipUnless(os.environ.get("FIT_ARCHIVE_TEST_DEVICE"), "requires a mounted disposable test volume")
    def test_local_disk_backup_deletes_only_the_test_ride(self):
        # Work only in a new disposable directory, never at the volume root or in rider settings.
        with tempfile.TemporaryDirectory(dir=os.environ["FIT_ARCHIVE_TEST_DEVICE"]) as isolated:
            self.source = Path(isolated).resolve()
            self.primary = self.source / "original.fit"
            self.primary.write_bytes((FIXTURES / "scenarios/rider-gps.fit").read_bytes())
            other = self.source / "other.fit"
            other.write_bytes((FIXTURES / "activities/cirqa.fit").read_bytes())
            backup = self.home / "Backup"
            backup.mkdir()
            self.configure(sources=[], backup=str(backup))
            plan = self.preview()
            ride_id = plan["bryton"]["id"]
            report = self.query("run", "--confirm", plan["proposal"], "--delete-source", str(backup))["rides"][0]
            self.assertEqual((report["status"], report["backup"]["status"], report["backup"]["cleanup"]),
                             ("archived", "local_verified", "deleted"))
            self.assertFalse(self.primary.exists())
            self.assertEqual(other.read_bytes(), (FIXTURES / "activities/cirqa.fit").read_bytes())
            for copy in (Path(report["backup"]["destination"]), Path(report["path"]).parent / "sources/bryton/original.fit"):
                self.assertEqual(hashlib.sha256(copy.read_bytes()).hexdigest(), ride_id)
            counts = self.counts.read_bytes()
            self.assertEqual(self.query("backup", "--id", ride_id, "--delete-source", str(backup))["rides"][0]["backup"]["cleanup"], "source_absent")
            self.assertEqual(self.counts.read_bytes(),counts)


if __name__ == "__main__":
    unittest.main()
