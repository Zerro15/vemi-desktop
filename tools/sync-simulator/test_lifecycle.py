import unittest

from lifecycle import Lifecycle, RecoveryJournal, may_send, recovery_action
from model import Simulation, clone, canonical, envelope, valid_envelope


class ProductionPolicy(unittest.TestCase):
    def setUp(self):
        self.s = Lifecycle()
        self.s.register("A")
        self.s.finish_snapshot(self.s.snapshot("A"), durable=True)

    def test_no_implicit_write_after_registration(self):
        self.s.register("B")
        self.assertEqual(self.s.commit("B", 1, "c", "m", 0, "body"), "bootstrap_required")

    def test_device_week_month_half_year_and_years(self):
        for day, state in [(7, "active"), (30, "inactive"), (89, "inactive"),
                           (90, "stale"), (180, "stale"), (1000, "stale")]:
            self.s.day = day
            self.assertEqual(self.s.state("A"), state)

    def test_revoked_device_cannot_rebootstrap_or_reuse_identity(self):
        self.s.revoke("A")
        self.assertEqual(self.s.state("A"), "revoked")
        with self.assertRaises(ValueError):
            self.s.snapshot("A")
        with self.assertRaises(ValueError):
            self.s.register("A")

    def test_gc_does_not_resurrect_old_create_after_receipt_expiry(self):
        create = ("A", 1, "create", "m", 0, "private work")
        self.s.commit(*create)
        self.s.commit("A", 1, "delete", "m", 1, "private work", delete=True)
        self.s.day = 30
        self.s.compact()
        self.assertIsNone(self.s.records["m"][1])
        self.assertIn("m", self.s.tombstones)
        self.s.day = 89
        self.s.compact()
        self.assertIn("m", self.s.tombstones)
        self.s.day = 90
        self.s.compact()
        self.assertNotIn("m", self.s.records)
        self.assertNotIsInstance(self.s.commit(*create), tuple)
        self.s.finish_snapshot(self.s.snapshot("A"), durable=True)
        self.assertEqual(self.s.commit(*create), "generation_changed")
        self.assertNotIn("m", self.s.records)
        self.assertEqual(recovery_action(ever_published=True, remote_present=False),
                         "recover_local_or_explicit_new_copy")

    def test_old_snapshot_cannot_grant_new_generation_write_lease(self):
        token = self.s.snapshot("A")
        self.s.rotate()
        self.assertFalse(self.s.finish_snapshot(token, durable=True))
        self.assertEqual(self.s.state("A"), "stale")

    def test_checkpoint_requires_durable_apply(self):
        self.s.rotate()
        self.assertFalse(self.s.finish_snapshot(self.s.snapshot("A"), durable=False))
        self.assertEqual(self.s.state("A"), "stale")

    def test_current_generation_cannot_skip_fresh_snapshot_barrier(self):
        self.s.rotate()
        self.assertEqual(self.s.commit("A", self.s.generation, "c", "m", 0, "work"),
                         "bootstrap_required")
        self.assertFalse(self.s.records)
        self.s.finish_snapshot(self.s.snapshot("A"), durable=True)
        self.assertIsInstance(self.s.commit("A", self.s.generation, "c", "m", 0, "work"), tuple)

    def test_cursor_floor_requires_snapshot_without_deleting_heads(self):
        self.s.commit("A", 1, "c", "m", 0, "work")
        self.s.expire_feed()
        self.assertEqual(self.s.state("A"), "stale")
        self.assertIn("m", self.s.records)
        self.assertTrue(self.s.finish_snapshot(self.s.snapshot("A"), durable=True))
        self.assertEqual(self.s.state("A"), "active")

    def test_duplicate_delivery_and_changed_payload(self):
        q = ("A", 1, "c", "m", 0, "work")
        result = self.s.commit(*q)
        self.assertEqual(self.s.commit(*q), result)
        self.assertEqual(self.s.seq, 1)
        self.assertEqual(self.s.commit("A", 1, "c", "m", 0, "different"), "key_reuse")

    def test_erase_invalidates_snapshot_and_removes_receipt_content(self):
        self.s.commit("A", 1, "c", "m", 0, "work")
        token = self.s.snapshot("A")
        self.s.erase("m")
        self.assertFalse(self.s.finish_snapshot(token, durable=True))
        self.assertIsNone(self.s.records["m"][1])
        self.assertFalse(self.s.receipts)

    def test_restore_fails_closed_and_then_fences_old_generation(self):
        with self.assertRaises(ValueError):
            self.s.restore_barrier(external_erasure_ledger_available=False)
        self.s.restore_barrier(external_erasure_ledger_available=True)
        self.assertEqual(self.s.state("A"), "stale")

    def test_unknown_provenance_quarantines(self):
        self.assertEqual(recovery_action(ever_published=False, remote_present=False,
                                         provenance_known=False), "quarantine")

    def test_local_only_and_account_device_denial_override_material(self):
        args = dict(cloud=True, account_grant=True, device_grant=True,
                    material_grant=True, local_only=False)
        self.assertTrue(may_send(**args))
        self.assertFalse(may_send(**dict(args, local_only=True)))
        for key in ("cloud", "account_grant", "device_grant", "material_grant"):
            self.assertFalse(may_send(**dict(args, **{key: False})))

    def test_journal_quota_keeps_unresolved_and_requires_durable_resolution(self):
        j = RecoveryJournal(max_entries=2, max_bytes=6)
        self.assertTrue(j.stage("a", b"abc"))
        self.assertTrue(j.stage("b", b"def"))
        self.assertFalse(j.stage("c", b"g"))
        self.assertFalse(j.resolve("a", 0, durable=False))
        j.compact(1000)
        self.assertEqual(set(j.entries), {"a", "b"})
        self.assertTrue(j.resolve("a", 1000, durable=True))
        j.compact(1029)
        self.assertIn("a", j.entries)
        j.compact(1030)
        self.assertNotIn("a", j.entries)
        self.assertIn("b", j.entries)

    def test_delayed_pull_does_not_apply_after_account_import_optout(self):
        sim = Simulation(771)
        a, b = sim.devices["A"], sim.devices["B"]
        a.create("shared", sync=True)
        a.push()
        sim.drain()
        b.pull()
        sim.step()  # server has already constructed a response
        b.accept_bootstrap = False
        sim.drain()
        self.assertFalse(b.vault)
        self.assertEqual(b.cursor, 0)

    def test_delayed_snapshot_does_not_apply_after_account_import_optout(self):
        sim = Simulation(772)
        a, b = sim.devices["A"], sim.devices["B"]
        a.create("shared", sync=True)
        a.push()
        sim.drain()
        b.bootstrap = {"offset": 0}
        b.pull()
        sim.step()
        b.accept_bootstrap = False
        sim.drain()
        self.assertFalse(b.vault)
        self.assertEqual(b.cursor, 0)

    def test_replayed_receipt_after_deny_is_content_free(self):
        sim = Simulation(773)
        a = sim.devices["A"]
        mid = a.create("sensitive", sync=True)
        wire = clone(next(iter(a.outbox.values())))
        wire.pop("sent")
        sim.heal()
        a.set_policy(mid, False, False)
        a.publish_policies()
        sim.drain()
        result = sim.server.push(a.auth, wire)
        self.assertEqual(result["outcome"], "accepted")
        self.assertTrue(result["receipt_only"])
        self.assertNotIn("sensitive", str(result))
        self.assertNotIn("envelope", result)
        self.assertNotIn("current", result)
        self.assertEqual(len(sim.server.feed["owner"]), 1)

    def test_file_descriptor_size_boundary(self):
        sim = Simulation(774)
        did = sim.devices["A"].id
        for size, accepted in [(0, True), (32 * 1024**2, True), (32 * 1024**2 + 1, False)]:
            data = canonical("fixture", dict(sha256="0" * 64, size=size,
                                              mime="application/octet-stream", name="a.bin"))
            e = envelope(sim.new_id("material"), did, 1, data, 0)
            e["storage_permissions"]["epoch"] = 1
            self.assertEqual(valid_envelope(e), accepted)

    def test_conflict_receipt_after_deny_does_not_disclose_other_branch(self):
        sim = Simulation(775)
        a, b = sim.devices["A"], sim.devices["B"]
        mid = a.create("initial", sync=True)
        sim.heal()
        b.set_policy(mid, True, False)
        sim.heal()
        a.edit(mid, body="remote sensitive branch")
        b.edit(mid, body="local work")
        wire = clone(next(iter(b.outbox.values())))
        wire.pop("sent")
        a.push()
        sim.drain()
        b.push()
        sim.drain()
        b.set_policy(mid, False, False)
        b.publish_policies()
        sim.drain()
        result = sim.server.push(b.auth, wire)
        self.assertEqual(result["outcome"], "conflict")
        self.assertTrue(result["receipt_only"])
        self.assertNotIn("remote sensitive branch", str(result))
        self.assertNotIn("current", result)


if __name__ == "__main__":
    unittest.main()
