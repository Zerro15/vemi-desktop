"""Synthetic journal/file crash model. No Vemi imports, no production Vault access."""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest
import uuid


class RecoveryRequired(Exception):
    pass


class Conflict(Exception):
    pass


class StaleGeneration(Exception):
    pass


def assert_synthetic_root(root):
    try:
        marker = (root / "simulation-only.txt").read_text()
    except OSError as error:
        raise RecoveryRequired("refusing a non-synthetic dataset") from error
    if (root.is_symlink() or (root / "vault.json").exists()
            or marker != "NEARBY SYNTHETIC MODEL ONLY\n"):
        raise RecoveryRequired("refusing a non-synthetic dataset")


def encoded(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def digest(value):
    return hashlib.sha256(encoded({"digestVersion": 1, "payload": value})).hexdigest()


def checksum(data):
    return hashlib.sha256(data).hexdigest()


def sync_directory(path):
    # POSIX model only; this does not prove Windows or power-loss durability.
    if os.name != "nt":
        fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)


def publish(path, data, fault=None):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as temp:
        temp.write(data)
        temp.flush()
        os.fsync(temp.fileno())
        temporary = Path(temp.name)
    if fault == "before_publish":
        os._exit(91)
    os.replace(temporary, path)
    if fault == "after_replace":
        os._exit(91)
    if fault == "unknown_write_result":
        raise OSError("synthetic error after replace")
    sync_directory(path.parent)


@contextlib.contextmanager
def exclusive_lock(root):
    assert_synthetic_root(root)
    with (root / ".simulation.lock").open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            lock.write(b"0")
            lock.flush()
            lock.seek(0)
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            except OSError as error:
                raise RecoveryRequired("another simulated writer owns the dataset") from error
        else:
            import fcntl
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as error:
                raise RecoveryRequired("another simulated writer owns the dataset") from error
        try:
            yield
        finally:
            if os.name == "nt":
                lock.seek(0)
                msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(lock, fcntl.LOCK_UN)


def initialize(root):
    root.mkdir()
    (root / "simulation-only.txt").write_text("NEARBY SYNTHETIC MODEL ONLY\n")
    (root / "materials").mkdir()
    (root / "journal.log").write_bytes(b"")
    with (root / "journal.log").open("rb") as log:
        os.fsync(log.fileno())
    publish(root / "generation.json", encoded({"activeGeneration": "g1"}))
    publish(root / "journal-head.json", encoded({"records": 0, "tailHash": ""}))
    sync_directory(root)


def source_bytes(material):
    header = dict(material)
    body = header.pop("body")
    return b"---synthetic-json\n" + encoded(header) + b"\n---\n" + body.encode()


def read_source(path):
    try:
        raw = path.read_bytes()
        prefix, body = raw.split(b"\n---\n", 1)
        header = json.loads(prefix.split(b"\n", 1)[1])
        if set(header) != {"id", "deleted", "title"} or not isinstance(header["deleted"], bool):
            raise ValueError("invalid synthetic schema")
        header["body"] = body.decode()
        return header, raw
    except (OSError, ValueError, KeyError) as error:
        raise RecoveryRequired("missing/corrupt synthetic source") from error


class JournalModel:
    """Caller holds the exclusive writer lock throughout lookup/create/recovery."""
    def __init__(self, root):
        self.root = Path(root)
        assert_synthetic_root(self.root)
        self.generation = json.loads((self.root / "generation.json").read_text())["activeGeneration"]

    def append(self, record):
        self.evidence()
        previous_lines = (self.root / "journal.log").read_bytes().splitlines()
        previous_hash = json.loads(previous_lines[-1])["sha256"] if previous_lines else ""
        frame = {"sequence": len(previous_lines) + 1, "previousHash": previous_hash, "record": record}
        envelope = {**frame, "sha256": checksum(encoded(frame))}
        with (self.root / "journal.log").open("ab") as log:
            log.write(encoded(envelope) + b"\n")
            log.flush()
            os.fsync(log.fileno())
        publish(self.root / "journal-head.json", encoded({"records": frame["sequence"], "tailHash": envelope["sha256"]}))

    def evidence(self):
        reservations = {}
        try:
            head = json.loads((self.root / "journal-head.json").read_bytes())
            chain = [""]
            for line in (self.root / "journal.log").read_bytes().splitlines(keepends=True):
                if not line.endswith(b"\n"):
                    raise ValueError("torn trailing record")
                envelope = json.loads(line)
                record = envelope["record"]
                frame = {field: envelope[field] for field in ("sequence", "previousHash", "record")}
                if (envelope["sequence"] != len(chain) or envelope["previousHash"] != chain[-1]
                        or checksum(encoded(frame)) != envelope["sha256"]):
                    raise ValueError("checksum mismatch")
                chain.append(envelope["sha256"])
                key = tuple(record["key"])
                if record["state"] == "PREPARED":
                    if key in reservations or any(v["id"] == record["id"] for v in reservations.values()):
                        raise ValueError("duplicate binding")
                    reservations[key] = record
                elif record["state"] == "COMMITTED":
                    if key not in reservations or reservations[key]["id"] != record["id"]:
                        raise ValueError("commit without matching reservation")
                    reservations[key]["committed"] = True
                else:
                    raise ValueError("unknown journal state")
            if head["records"] >= len(chain) or chain[head["records"]] != head["tailHash"]:
                raise ValueError("lost journal frames behind durable head")
            return reservations
        except (OSError, ValueError, KeyError, TypeError) as error:
            raise RecoveryRequired("canonical journal corrupt/unavailable") from error

    def rebuild(self):
        evidence = self.evidence()
        rows = []
        for key, reservation in evidence.items():
            path = self.root / "materials" / (reservation["id"] + ".md")
            material, raw = read_source(path)
            if material["id"] != reservation["id"]:
                raise RecoveryRequired("material identity mismatch")
            if not reservation.get("committed"):
                if checksum(raw) != reservation["initialSourceHash"]:
                    raise RecoveryRequired("ambiguous prepared source")
                self.append({"state": "COMMITTED", "key": list(key), "id": material["id"]})
            rows.append((json.dumps(key), reservation["digest"], material["id"], int(material["deleted"])))
        # Derived state is published only after all evidence/source checks pass.
        with sqlite3.connect(self.root / "derived.sqlite") as database:
            database.execute("CREATE TABLE IF NOT EXISTS receipts (k TEXT PRIMARY KEY, digest TEXT, id TEXT UNIQUE, deleted INTEGER)")
            database.execute("DELETE FROM receipts")
            database.executemany("INSERT INTO receipts VALUES (?,?,?,?)", rows)
        return evidence

    def accept(self, key, payload, fault=None):
        if key[0] != self.generation:
            raise StaleGeneration(key[0])
        evidence = self.evidence()
        if key in evidence:
            if evidence[key]["digest"] != digest(payload):
                raise Conflict("same K, different semantic payload")
            self.rebuild()  # Missing PREPARED target never causes an automatic recreate.
            material, _ = read_source(self.root / "materials" / (evidence[key]["id"] + ".md"))
            return material["id"], material["deleted"]
        self.rebuild()  # No creation while another reservation is unresolved.
        if fault == "before_prepare":
            os._exit(91)
        material = {"id": str(uuid.uuid4()), "title": payload["title"], "body": payload["body"], "deleted": False}
        raw = source_bytes(material)
        self.append({"state": "PREPARED", "key": list(key), "id": material["id"],
                     "digest": digest(payload), "initialSourceHash": checksum(raw)})
        if fault == "after_prepare":
            os._exit(91)
        try:
            publish(self.root / "materials" / (material["id"] + ".md"), raw, fault)
        except OSError as error:
            raise RecoveryRequired("unknown source publication outcome; reread evidence") from error
        if fault == "before_receipt":
            os._exit(91)
        self.append({"state": "COMMITTED", "key": list(key), "id": material["id"]})
        if fault == "before_sqlite":
            os._exit(91)
        self.rebuild()
        return material["id"], False


PAYLOAD = {"type": "text", "title": "EXAMPLE", "body": "synthetic accepted content"}
KEY = ("g1", "authenticated-test-key", "test-transfer")


def child_accept(root, fault):
    with exclusive_lock(Path(root)):
        JournalModel(root).accept(KEY, PAYLOAD, fault)


class CrashTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name) / "dataset"
        initialize(self.root)

    def tearDown(self):
        self.temp.cleanup()

    def accept(self, key=KEY, payload=PAYLOAD, fault=None):
        with exclusive_lock(self.root):
            return JournalModel(self.root).accept(key, payload, fault)

    def crash(self, point):
        result = subprocess.run([sys.executable, __file__, "--crash-child", str(self.root), point], check=False)
        self.assertEqual(result.returncode, 91)

    def test_crash_before_publication_reserves_id_and_fails_closed(self):
        for point in ("after_prepare", "before_publish"):
            with self.subTest(point=point):
                if point != "after_prepare":
                    self.tearDown()
                    self.setUp()
                self.crash(point)
                reserved = JournalModel(self.root).evidence()[KEY]["id"]
                self.assertEqual(list((self.root / "materials").glob("*.md")), [])
                with self.assertRaises(RecoveryRequired):
                    self.accept()
                self.assertEqual(JournalModel(self.root).evidence()[KEY]["id"], reserved)

    def test_crash_before_reservation_can_retry_normally(self):
        self.crash("before_prepare")
        self.accept()
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)

    def test_process_crash_after_publish_recovers_same_id_without_sqlite(self):
        for point in ("after_replace", "before_receipt", "before_sqlite"):
            with self.subTest(point=point):
                if point != "after_replace":
                    self.tearDown()
                    self.setUp()
                self.crash(point)
                reserved = JournalModel(self.root).evidence()[KEY]["id"]
                (self.root / "derived.sqlite").unlink(missing_ok=True)
                self.assertEqual(self.accept()[0], reserved)
                self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)

    def test_unknown_write_outcome_is_reconciled_not_recaptured(self):
        with self.assertRaises(RecoveryRequired):
            self.accept(fault="unknown_write_result")
        reserved = JournalModel(self.root).evidence()[KEY]["id"]
        self.assertEqual(self.accept()[0], reserved)

    def test_semantic_digest_conflict_and_json_field_order(self):
        first = self.accept()
        reordered = dict(reversed(list(PAYLOAD.items())))
        self.assertEqual(self.accept(payload=reordered), first)
        with self.assertRaises(Conflict):
            self.accept(payload={**PAYLOAD, "body": "different"})
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)

    def test_parallel_processes_cannot_publish_two_materials(self):
        children = [subprocess.Popen([sys.executable, __file__, "--repeat-child", str(self.root)], stdout=subprocess.DEVNULL) for _ in range(8)]
        codes = [child.wait() for child in children]
        self.assertTrue(all(code in (0, 73) for code in codes), codes)
        self.assertIn(0, codes)
        identifier = self.accept()[0]
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)
        self.assertEqual(JournalModel(self.root).evidence()[KEY]["id"], identifier)

    def test_edit_and_soft_delete_preserve_journal_identity(self):
        identifier = self.accept()[0]
        path = self.root / "materials" / (identifier + ".md")
        material, _ = read_source(path)
        material.update(body="edited later", deleted=True)
        publish(path, source_bytes(material))
        (self.root / "derived.sqlite").unlink()
        self.assertEqual(self.accept(), (identifier, True))
        self.assertEqual(read_source(path)[0]["body"], "edited later")

    def test_late_analysis_error_does_not_change_saved_binding(self):
        def capture_then_fail_analysis():
            self.accept()
            raise RuntimeError("synthetic local analysis failure after commit")
        with self.assertRaises(RuntimeError):
            capture_then_fail_analysis()
        identifier = JournalModel(self.root).evidence()[KEY]["id"]
        self.assertEqual(self.accept()[0], identifier)
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)

    def test_valid_frame_truncation_is_detected_by_durable_head(self):
        self.accept()
        (self.root / "journal.log").write_bytes(b"")
        with self.assertRaises(RecoveryRequired):
            self.accept()

    def test_prepared_source_modified_externally_requires_recovery(self):
        self.crash("before_receipt")
        identifier = JournalModel(self.root).evidence()[KEY]["id"]
        path = self.root / "materials" / (identifier + ".md")
        material, _ = read_source(path)
        material["body"] = "external change before completion"
        publish(path, source_bytes(material))
        with self.assertRaises(RecoveryRequired):
            self.accept()
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 1)

    def test_erasure_of_all_evidence_is_outside_guarantee(self):
        original = self.accept()[0]
        # Demonstrates the boundary, not a recovery policy: losing BOTH independent
        # evidence files is indistinguishable from a dataset without transfers.
        (self.root / "journal.log").write_bytes(b"")
        publish(self.root / "journal-head.json", encoded({"records": 0, "tailHash": ""}))
        (self.root / "derived.sqlite").unlink()
        replacement = self.accept()[0]
        self.assertNotEqual(original, replacement)
        self.assertEqual(len(list((self.root / "materials").glob("*.md"))), 2)

    def test_corrupt_evidence_or_missing_committed_source_fails_closed(self):
        identifier = self.accept()[0]
        path = self.root / "materials" / (identifier + ".md")
        path.unlink()
        with self.assertRaises(RecoveryRequired):
            self.accept()
        with (self.root / "journal.log").open("ab") as log:
            log.write(b'{"torn-origin":')
        with self.assertRaises(RecoveryRequired):
            self.accept()
        self.assertEqual(list((self.root / "materials").glob("*.md")), [])

    def test_old_snapshot_restore_requires_new_generation(self):
        snapshot = Path(self.temp.name) / "snapshot"
        shutil.copytree(self.root, snapshot)
        self.accept()
        self.assertTrue(self.root.resolve().is_relative_to(Path(self.temp.name).resolve()))
        shutil.rmtree(self.root)
        shutil.copytree(snapshot, self.root)
        publish(self.root / "generation.json", encoded({"activeGeneration": "g2"}))
        with self.assertRaises(StaleGeneration):
            self.accept()
        self.assertEqual(list((self.root / "materials").glob("*.md")), [])

    def test_current_snapshot_rebuild_preserves_receipt(self):
        identifier = self.accept()[0]
        snapshot = Path(self.temp.name) / "snapshot"
        shutil.copytree(self.root, snapshot, ignore=shutil.ignore_patterns("derived.sqlite", ".simulation.lock"))
        self.assertTrue(self.root.resolve().is_relative_to(Path(self.temp.name).resolve()))
        shutil.rmtree(self.root)
        shutil.copytree(snapshot, self.root)
        # Inspect retained history before activating a restored generation.
        with exclusive_lock(self.root):
            JournalModel(self.root).rebuild()
        self.assertEqual(JournalModel(self.root).evidence()[KEY]["id"], identifier)

    def test_provenance_only_clean_removal_counterexample(self):
        # Reference A: an optional field in an otherwise valid legacy document.
        document = {"id": "A", "body": "original", "origin": {"key": list(KEY), "digest": digest(PAYLOAD)}}
        changed = {**document, "body": "edited"}
        self.assertEqual(changed["origin"], document["origin"])
        del changed["origin"]
        rebuilt_origins = {tuple(m["origin"]["key"]): m["id"] for m in [changed] if "origin" in m}
        self.assertNotIn(KEY, rebuilt_origins)  # Valid omission erases dedup evidence.
        # B keeps the authoritative binding outside mutable Material content.
        identifier = self.accept()[0]
        self.assertEqual(JournalModel(self.root).evidence()[KEY]["id"], identifier)


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--crash-child":
        child_accept(sys.argv[2], sys.argv[3])
    elif len(sys.argv) == 3 and sys.argv[1] == "--repeat-child":
        try:
            child_accept(sys.argv[2], None)
        except RecoveryRequired:
            sys.exit(73)
    else:
        unittest.main()
