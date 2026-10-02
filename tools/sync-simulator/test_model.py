import unittest

from model import Simulation, Packet, clone, digest, blob_hash


class Scenarios(unittest.TestCase):
    def setUp(self):
        self.s = Simulation(seed=12026)
        self.a, self.b = self.s.devices.values()

    def shared(self, original=None):
        mid = self.a.create("source", sync=True, original=original)
        self.s.heal()
        self.b.set_policy(mid, True, False)  # explicit local consent, never inferred from an envelope
        self.s.heal()
        return mid

    def test_01_create_receives(self):
        mid = self.shared()
        self.assertEqual(self.b.vault[mid].data["body"], "source")

    def test_02_offline_edit_edit(self):
        mid = self.shared()
        self.a.online = False
        self.a.edit(mid, body="A edit")
        self.b.edit(mid, body="B edit")
        self.b.push()
        self.s.drain()
        self.s.heal()
        self.assertEqual(self.a.vault[mid].data, self.b.vault[mid].data)
        self.assertTrue(any(c["candidate"]["data"]["body"] == "A edit"
                            for c in self.a.conflicts.values()))

    def test_03_offline_delete_edit(self):
        mid = self.shared()
        self.a.online = False
        self.a.delete(mid)
        self.b.edit(mid, body="preserve B")
        self.b.push()
        self.s.drain()
        self.s.heal()
        self.assertEqual(self.a.vault[mid].data["body"], "preserve B")
        self.assertTrue(any(c["candidate"]["data"]["deleted_at"] is not None
                            for c in self.a.conflicts.values()))

    def test_04_duplicate_push(self):
        self.a.create(sync=True)
        self.s.duplicate = 1
        self.a.push()
        self.s.drain()
        self.assertEqual(len(self.s.server.feed["owner"]), 1)

    def test_05_duplicate_pull(self):
        mid = self.shared()
        self.a.edit(mid, body="second")
        self.a.push()
        self.s.drain()
        self.s.duplicate = 1
        self.b.pull()
        self.s.drain()
        self.assertEqual(self.b.vault[mid].data["body"], "second")
        self.assertEqual(self.b.vault[mid].base_revision, 2)

    def test_06_reorder(self):
        mid = self.shared()
        self.a.edit(mid, body="2")
        self.a.push()
        self.s.drain()
        self.b.pull()  # response containing r2 deliberately held
        self.s.step()
        stale_response = self.s.packets.pop()
        self.a.edit(mid, body="3")
        self.s.heal()
        self.b.receive(stale_response)
        self.assertEqual(self.b.vault[mid].base_revision, 3)
        self.assertEqual(self.b.vault[mid].data["body"], "3")

    def test_07_crash_before_pull_ack(self):
        mid = self.a.create(sync=True)
        self.a.push()
        self.s.drain()
        self.b.pull()
        self.s.step()  # server returns page
        self.s.step()  # durable apply, ack emitted
        self.s.packets.clear()  # lose ack
        self.b.crash()
        self.b.restart()
        self.s.heal()
        self.assertIn(mid, self.b.vault)
        self.assertEqual(self.s.server.acks[self.b.id], self.b.cursor)

    def test_08_crash_after_commit_before_receipt(self):
        mid = self.a.create(sync=True)
        self.a.push()
        self.s.step()  # policy
        self.s.step()  # commit
        self.a.crash()
        self.s.drain()  # receipt dropped while crashed
        self.assertTrue(self.a.outbox)
        self.s.heal()
        self.assertEqual(len(self.s.server.feed["owner"]), 1)
        self.assertFalse(self.a.outbox)
        self.assertEqual(self.b.vault[mid].base_revision, 1)

    def test_09_stale_revision(self):
        mid = self.shared()
        self.a.edit(mid, body="A")
        self.b.edit(mid, body="B")
        self.s.heal()
        self.assertEqual(len(self.s.server.feed["owner"]), 2)
        self.assertEqual(len(self.b.conflicts), 1)

    def test_10_concurrent_creates(self):
        x, y = self.a.create("A", sync=True), self.b.create("B", sync=True)
        self.s.heal()
        self.assertNotEqual(x, y)
        self.assertEqual(set(self.a.vault), {x, y})
        self.assertEqual(set(self.b.vault), {x, y})

    def test_11_revoke_before_upload(self):
        mid = self.a.create(sync=True, original=b"original")
        self.a.set_policy(mid, False, False)
        self.s.heal()
        self.assertNotIn(("owner", mid), self.s.server.records)
        self.assertFalse(self.s.transmissions)

    def test_12_local_only(self):
        mid = self.a.create("private")
        self.a.edit(mid, body="private edit")
        self.s.heal()
        self.assertNotIn(mid, self.b.vault)
        self.assertFalse(self.s.server.records)
        self.assertFalse(self.s.server.policies)
        self.assertFalse(self.s.transmissions)

    def test_13_cloud_ai_denied(self):
        mid = self.shared()
        self.a.request_ai(mid)
        self.s.drain()
        self.s.server.run_ai()
        self.assertFalse(self.s.server.ai_queue)
        self.assertFalse(self.s.server.ai_completed)

    def test_14_original_interrupted(self):
        mid = self.shared(original=b"complete original")
        self.a.file_init(mid)
        self.s.drain()
        self.a.file_put(mid, interrupt=True)
        self.s.drain()
        self.assertFalse(self.s.server.blobs)
        self.a.file_put(mid)
        self.s.drain()
        self.assertEqual(list(self.s.server.blobs.values()), [b"complete original"])

    def test_15_same_original_twice(self):
        mid = self.shared(original=b"blob")
        self.a.file_init(mid)
        self.s.drain()
        self.a.file_put(mid)
        self.a.file_put(mid)
        self.s.drain()
        self.assertEqual(len(self.s.server.blobs), 1)
        before = len([t for t in self.s.transmissions if t["kind"] == "file_put"])
        self.a.edit(mid, metadata={"title": "renamed", "tags": []})
        self.s.heal()
        self.assertEqual(before, len([t for t in self.s.transmissions if t["kind"] == "file_put"]))

    def test_16_tombstone(self):
        mid = self.shared()
        self.a.delete(mid)
        self.s.heal()
        self.assertIsNotNone(self.b.vault[mid].data["deleted_at"])
        self.assertEqual(self.a.vault[mid].data, self.b.vault[mid].data)

    def test_17_stale_device_after_retention(self):
        mid = self.shared()
        self.b.online = False
        self.b.edit(mid, body="old offline work")
        self.a.delete(mid)
        self.a.push()
        self.s.drain()
        self.s.server.floor["owner"] = 2
        self.s.heal()
        self.assertIsNotNone(self.b.vault[mid].data["deleted_at"])
        self.assertTrue(self.b.conflicts)
        self.assertEqual(self.b.cursor, 2)

    def test_18_missing_server_file(self):
        mid = self.shared(original=b"file")
        self.b.file_get(mid)
        self.s.drain()
        self.assertIn("server_missing_file", self.b.events)
        self.assertIn(mid, self.b.vault)
        self.a.file_init(mid)
        self.s.drain()
        self.a.file_put(mid)
        self.s.drain()
        self.b.file_get(mid)
        self.s.drain()
        self.assertEqual(self.b.originals[blob_hash(b"file")], b"file")

    def test_19_rebuild_sqlite_preserves_journal(self):
        mid = self.a.create("Markdown survives", sync=True)
        pending = clone(self.a.outbox)
        self.a.index.clear()
        self.a.rebuild_index()
        self.assertEqual(self.a.outbox, pending)
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["body"], "Markdown survives")

    def test_20_memory_reanalysis(self):
        mid = self.shared()
        memory = {"text": "user choice", "confirmed_at": "2026-10-02T00:00:00Z"}
        action = dict(id=self.s.new_id("action"), source_material_id=mid, kind="task", title="Keep")
        self.a.edit(mid, confirmed_memory=memory, derived_entities=[action])
        self.a.reanalyze(mid, {"summary": "different AI", "memory": "overwrite?"})
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["confirmed_memory"], memory)
        self.assertEqual(self.b.vault[mid].data["derived_entities"], [action])
        self.assertIsNone(self.s.server.records[("owner", mid)]["analysis"])

    def test_ai_only_does_not_enable_sync(self):
        mid = self.a.create("AI only", ai=True)
        self.a.publish_policies()
        self.s.drain()
        self.a.request_ai(mid)
        self.s.drain()
        self.s.server.run_ai()
        self.assertEqual(len(self.s.server.ai_completed), 1)
        self.assertFalse(self.s.server.records)
        self.s.assert_invariants()

    def test_revocation_fences_old_ai_and_upload(self):
        mid = self.shared(original=b"file")
        self.a.set_policy(mid, True, True)
        self.a.publish_policies()
        self.s.drain()
        self.a.request_ai(mid)
        self.a.file_init(mid)
        self.s.drain()
        self.a.set_policy(mid, False, False)
        self.a.publish_policies()
        self.s.drain()
        self.s.server.run_ai()
        self.a.file_put(mid)
        self.s.drain()
        self.assertFalse(self.s.server.ai_completed)
        self.assertFalse(self.s.server.blobs)
        self.assertIn(("owner", mid), self.s.server.records)  # no implicit cloud deletion

    def test_device_revocation(self):
        self.a.create(sync=True)
        self.a.push()
        self.s.server.revoke(self.a.id)
        self.s.drain()
        self.assertFalse(self.s.server.records)

    def test_key_reuse_and_unsupported_version(self):
        mid = self.a.create(sync=True)
        q = clone(next(iter(self.a.outbox.values())))
        q.pop("sent")
        self.a.publish_policies()
        self.s.drain()
        self.s.server.push(self.a.auth, q)
        q["envelope"]["data"]["body"] = "different bytes with same key"
        self.assertEqual(self.s.server.push(self.a.auth, q)["error"], "key_reuse")
        q["change_id"] = self.s.new_id("change")
        q["schema_version"] = 2
        self.assertEqual(self.s.server.push(self.a.auth, q)["error"], "invalid_contract")
        self.assertEqual(self.s.server.records[("owner", mid)]["data"]["body"], "text")

    def test_local_only_ignores_remote_snapshot(self):
        mid = self.shared()
        self.a.set_policy(mid, False, False)
        self.a.edit(mid, body="now private")
        self.b.edit(mid, body="remote later")
        self.s.heal()
        self.assertEqual(self.a.vault[mid].data["body"], "now private")
        self.assertEqual(self.b.vault[mid].data["body"], "remote later")

    def test_edit_while_receipt_in_flight(self):
        mid = self.a.create("first", sync=True)
        self.a.push()
        self.s.step()
        self.s.step()
        self.a.edit(mid, body="later local edit")
        self.s.heal()
        self.b.set_policy(mid, True, False)
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["body"], "later local edit")
        self.assertEqual(self.b.vault[mid].base_revision, 2)

    def test_owner_isolation(self):
        mid = self.shared(original=b"secret")
        self.s.server.register(self.b.id, "other-owner", self.b.incarnation)
        self.b.owner = "other-owner"
        self.b.cursor = 0
        self.b.cloud.clear()
        self.b.vault.clear()
        self.b.exposed.clear()
        self.b.pull()
        self.s.drain()
        self.assertFalse(self.b.vault)
        self.assertNotIn(("other-owner", mid), self.s.server.records)

    def test_snapshot_pages_consistent_with_concurrent_write(self):
        ids = [self.a.create(str(i), sync=True) for i in range(5)]
        self.a.push()
        self.s.drain()
        self.b.bootstrap = {"offset": 0}
        self.b.pull(limit=2)
        self.s.drain()
        self.a.edit(ids[-1], body="changed during snapshot")
        self.s.heal()
        for mid in ids:
            self.b.set_policy(mid, True, False)
        self.s.heal()
        self.assertEqual(self.a.cloud, self.b.cloud)
        self.assertEqual(self.b.vault[ids[-1]].data["body"], "changed during snapshot")

    def test_pause_read_and_resume_after_skipped_cursor(self):
        mid = self.shared()
        self.b.set_policy(mid, False, False)
        self.a.edit(mid, body="while B paused")
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["body"], "source")
        self.assertEqual(self.b.cursor, 2)  # cursor scans exclusions without delivering bodies
        self.b.set_policy(mid, True, False)
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["body"], "while B paused")

    def test_edit_after_delete_preserved_no_resurrection(self):
        mid = self.shared()
        self.b.edit(mid, body="offline edit")
        self.a.delete(mid)
        self.a.push()
        self.s.drain()
        self.s.heal()
        self.assertIsNotNone(self.b.vault[mid].data["deleted_at"])
        self.assertTrue(any(c["candidate"]["data"]["body"] == "offline edit"
                            for c in self.b.conflicts.values()))

    def test_delete_delete_keeps_single_tombstone(self):
        mid = self.shared()
        self.a.delete(mid)
        self.b.delete(mid)
        self.s.heal()
        self.assertEqual(len(self.s.server.feed["owner"]), 2)
        self.assertEqual(self.a.vault[mid].data, self.b.vault[mid].data)

    def test_explicit_bootstrap_opt_in(self):
        self.b.accept_bootstrap = False
        self.a.create(sync=True)
        self.s.heal()
        self.assertFalse(self.b.vault)

    def test_file_descriptor_changed_while_uploading(self):
        mid = self.shared(original=b"original")
        self.a.file_init(mid)
        self.s.drain()
        self.a.delete(mid)
        self.a.push()
        self.s.drain()
        self.a.file_put(mid)
        self.s.drain()
        self.assertFalse(self.s.server.blobs)

    def test_denied_epoch_delivered_before_old_content(self):
        mid = self.a.create(sync=True)
        self.a.push()
        old_packets = self.s.packets
        self.s.packets = []
        self.a.set_policy(mid, False, False)
        self.a.publish_policies()  # previously emitted ID can be denied without sending body
        self.s.drain()
        self.s.packets = old_packets
        self.s.drain()
        self.assertFalse(self.s.server.records)

    def test_metadata_metadata_preserves_both(self):
        mid = self.shared()
        self.a.edit(mid, metadata={"title": "A title", "tags": ["A"]})
        self.b.edit(mid, metadata={"title": "B title", "tags": ["B"]})
        self.s.heal()
        self.assertEqual(self.a.vault[mid].data["metadata"]["title"], "A title")
        self.assertTrue(any(c["candidate"]["data"]["metadata"]["title"] == "B title"
                            for c in self.b.conflicts.values()))

    def test_original_metadata_conflict(self):
        mid = self.shared(original=b"old")
        new = b"new original"
        desc = dict(sha256=blob_hash(new), size=len(new), mime="application/octet-stream", name="new.bin")
        self.a.originals[desc["sha256"]] = new
        self.a.edit(mid, original=desc)
        self.b.edit(mid, metadata={"title": "B title", "tags": []})
        self.s.heal()
        self.assertEqual(self.a.vault[mid].data["original"], desc)
        self.assertTrue(self.b.conflicts)
        self.assertEqual(len(self.a.originals), 2)  # no silent original purge

    def test_memory_reanalysis_on_other_device(self):
        mid = self.shared()
        self.a.edit(mid, confirmed_memory={"text": "accepted"})
        self.b.reanalyze(mid, {"proposed": "not accepted"})
        self.s.heal()
        self.assertEqual(self.b.vault[mid].data["confirmed_memory"], {"text": "accepted"})
        self.assertEqual(self.b.analysis[mid], {"proposed": "not accepted"})

    def test_client_missing_file_repair(self):
        mid = self.shared(original=b"source")
        self.a.file_init(mid)
        self.s.drain()
        self.a.file_put(mid)
        self.s.drain()
        self.a.originals.clear()
        self.a.file_get(mid)
        self.s.drain()
        self.assertEqual(self.a.originals[blob_hash(b"source")], b"source")

    def test_unknown_nested_contract_fields_fail_closed(self):
        self.a.create(sync=True)
        q = clone(next(iter(self.a.outbox.values())))
        q.pop("sent")
        self.a.publish_policies()
        self.s.drain()
        for field in ("hashes", "storage_permissions"):
            changed = clone(q)
            changed["envelope"][field]["surprise"] = "x"
            self.assertEqual(self.s.server.push(self.a.auth, changed)["error"], "invalid_contract")
        self.assertFalse(self.s.server.records)

    def test_invalid_permission_type_rejected(self):
        self.a.create(sync=True)
        q = clone(next(iter(self.a.outbox.values())))
        q.pop("sent")
        q["envelope"]["storage_permissions"]["cloud_ai_allowed"] = "false"
        self.assertEqual(self.s.server.push(self.a.auth, q)["error"], "invalid_contract")

    def test_policy_control_types_fail_closed(self):
        mid = self.a.create("private")
        correct = dict(mid=mid, epoch=1, sync=False, ai=False)
        for field, value in [("sync", "false"), ("ai", "false"), ("epoch", True),
                             ("epoch", -1), ("mid", "not-a-uuid"), ("unexpected", True)]:
            payload = dict(correct, **{field: value})
            self.s.server.handle(Packet(0, 0, "A", "server", "policy", payload, self.a.auth))
            self.assertFalse(self.s.server.policies)
            self.assertFalse(self.s.server.allowed(self.a.auth, mid, 1, "sync"))
            self.assertFalse(self.s.server.allowed(self.a.auth, mid, 1, "ai"))

    def test_receive_never_grants_sync_or_ai(self):
        mid = self.a.create("shared by A", sync=True)
        self.s.heal()
        self.assertFalse(self.b.vault[mid].sync)
        self.assertFalse(self.b.vault[mid].ai)
        self.b.edit(mid, body="private local B edit")
        self.s.heal()
        self.assertFalse(any(t["device"] == "B" for t in self.s.transmissions))
        self.assertEqual(self.s.server.records[("owner", mid)]["data"]["body"], "shared by A")

    def test_exact_policy_retry_returns_receipt(self):
        mid = self.a.create(sync=True)
        q = dict(mid=mid, epoch=self.a.vault[mid].epoch, sync=True, ai=False)
        p = Packet(0, 0, "A", "server", "policy", q, self.a.auth)
        self.s.server.handle(p)
        self.s.server.handle(p)
        responses = [p.payload["result"] for p in self.s.packets]
        self.assertEqual(len(responses), 2)
        self.assertEqual(responses[0], responses[1])

    def test_ack_rejects_unissued_cursor(self):
        self.a.create(sync=True)
        self.a.push()
        self.s.drain()
        self.s.server.handle(Packet(0, 0, "B", "server", "ack", {"cursor": 1}, self.b.auth))
        self.assertEqual(self.s.server.acks[self.b.id], 0)
        self.assertEqual(self.s.packets[0].payload["result"]["error"], "invalid_cursor")


def model_run(seed):
    s = Simulation(seed, devices=2 + seed % 4)
    a = s.devices["A"]
    mid = a.create("initial", sync=True)
    s.heal()
    for d in s.devices.values():
        if d is not a:
            d.set_policy(mid, True, False)  # explicit harness actor action
    s.heal()
    for round_number in range(5):
        authored = set()
        for d in s.devices.values():
            private = d.create(f"private seed={seed} round={round_number}")
            d.request_ai(private)
            value = f"seed={seed}/round={round_number}/device={d.name}"
            authored.add(value)
            d.edit(mid, body=value)
            d.online = s.rng.choice([True, False])
            s.drop, s.duplicate, s.latency = .25, .35, 8
            d.push()
            d.pull()
        s.drain()
        victim = s.devices[s.rng.choice(list(s.devices))]
        victim.crash()
        s.heal()
        s.assert_invariants()
        assert all(t["sync"] or t["ai"] for t in s.transmissions), (seed, "unauthorized egress")
        preserved = {e["envelope"]["data"]["body"] for e in s.server.feed["owner"]}
        for d in s.devices.values():
            preserved.update(r.data["body"] for r in d.vault.values())
            for c in d.conflicts.values():
                candidate = c["candidate"]
                preserved.add(candidate.get("data", candidate)["body"])
            assert not d.outbox, (seed, d.name, d.outbox)
            assert d.cloud == a.cloud, (seed, "replicated head convergence")
        assert authored <= preserved, (seed, "lost edits", authored - preserved)
    a.delete(mid)
    s.heal()
    for d in s.devices.values():
        assert d.vault[mid].data["deleted_at"] is not None, (seed, "tombstone")
    return digest(s.trace)


class ModelProperties(unittest.TestCase):
    def test_seeded_model_100_seeds(self):
        for seed in range(100):
            with self.subTest(seed=seed):
                model_run(seed)

    def test_exact_seed_replays_network_trace(self):
        self.assertEqual(model_run(8128), model_run(8128))


if __name__ == "__main__":
    unittest.main()
