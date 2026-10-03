"""Logical retention/fencing model, not storage, auth, timers or production code.

The network/CAS simulator models one history generation. This complementary model
exercises generation barriers across bounded history, restore and device lifetimes.
Time and identities are deterministic. Durability and authenticated handshake are
assumptions explicitly passed by test actors, not verified filesystem operations.
"""
from dataclasses import dataclass


def may_send(*, cloud, account_grant, device_grant, material_grant, local_only):
    return not local_only and all(x is True for x in
                                  (cloud, account_grant, device_grant, material_grant))


def recovery_action(*, ever_published, remote_present, provenance_known=True):
    if not provenance_known:
        return "quarantine"
    if ever_published and not remote_present:
        return "recover_local_or_explicit_new_copy"
    return "reconcile" if remote_present else "explicit_first_publish"


@dataclass
class Lease:
    ack: int
    checkpoint_day: int
    generation: int
    revoked: bool = False


class Lifecycle:
    def __init__(self):
        self.day = 0
        self.generation = 1  # monotonically allocated logical IDs; real deployment uses fresh opaque IDs
        self.seq = 0
        self.floor = 0
        self.leases = {}
        self.records = {}
        self.tombstones = {}  # mid -> (day, deletion seq), content not needed by GC
        self.receipts = {}

    def register(self, did):
        if did in self.leases:
            raise ValueError("device identity cannot be reused")
        self.leases[did] = Lease(0, self.day, 0)  # registration alone cannot write

    def snapshot(self, did):
        lease = self.leases[did]
        if lease.revoked:
            raise ValueError("revoked")
        return (did, self.generation, self.seq)

    def finish_snapshot(self, token, *, durable):
        did, generation, watermark = token
        lease = self.leases[did]
        if lease.revoked or generation != self.generation or not durable:
            return False
        lease.ack = max(lease.ack, watermark)
        lease.checkpoint_day = self.day
        lease.generation = generation
        return True

    def state(self, did):
        lease = self.leases[did]
        if lease.revoked:
            return "revoked"
        age = self.day - lease.checkpoint_day
        if age >= 90 or lease.ack < self.floor or lease.generation != self.generation:
            return "stale"
        return "inactive" if age >= 30 else "active"

    def revoke(self, did):
        self.leases[did].revoked = True

    def rotate(self):
        self.generation += 1
        self.floor = self.seq

    def commit(self, did, generation, cid, mid, base, body, *, delete=False):
        # Boundary check comes BEFORE receipt/missing-ID lookup. Old retries cannot create.
        if did not in self.leases or self.state(did) in {"revoked", "stale"}:
            return "bootstrap_required"
        if generation != self.generation:
            return "generation_changed"
        key = (did, cid)
        payload = (generation, mid, base, body, delete)
        if key in self.receipts:
            _, previous, result = self.receipts[key]
            return result if previous == payload else "key_reuse"
        current = self.records.get(mid)
        revision = current[0] if current else 0
        if mid in self.tombstones or base != revision:
            result = "conflict"
        else:
            self.seq += 1
            self.records[mid] = (revision + 1, body)
            if delete:
                self.tombstones[mid] = (self.day, self.seq)
            result = ("accepted", revision + 1, self.seq)
        self.receipts[key] = (self.day, payload, result)
        return result

    def compact(self):
        # Content retention is distinct from the longer metadata anti-replay barrier.
        for mid, (day, _) in self.tombstones.items():
            if self.day - day >= 30 and mid in self.records:
                self.records[mid] = (self.records[mid][0], None)
        expired = [mid for mid, (day, _) in self.tombstones.items() if self.day - day >= 90]
        old_receipts = [key for key, (day, _, _) in self.receipts.items() if self.day - day >= 90]
        if expired or old_receipts:
            # Non-acking devices and all old sessions are fenced BEFORE data removal.
            self.rotate()
            for mid in expired:
                del self.records[mid]
                del self.tombstones[mid]
            for key in old_receipts:
                del self.receipts[key]

    def expire_feed(self):
        # Cursor GC need not erase Material heads. Anyone behind floor must bootstrap.
        self.floor = self.seq

    def erase(self, mid):
        self.seq += 1
        revision = self.records.get(mid, (0, None))[0] + 1
        self.records[mid] = (revision, None)
        self.tombstones[mid] = (self.day, self.seq)
        # No receipt may keep an erased body. New generation makes lost outcomes recovery-only.
        self.receipts = {k: v for k, v in self.receipts.items() if v[1][1] != mid}
        self.rotate()

    def restore_barrier(self, *, external_erasure_ledger_available):
        if not external_erasure_ledger_available:
            raise ValueError("must not serve restored backup")
        self.rotate()  # logical model: real fresh generation must be outside rollback domain


class RecoveryJournal:
    def __init__(self, max_entries=10_000, max_bytes=1024**3):
        self.entries = {}
        self.max_entries, self.max_bytes = max_entries, max_bytes

    def stage(self, key, data):
        if key in self.entries:
            if self.entries[key][0] != data:
                raise ValueError("immutable identity")
            return True
        if (len(self.entries) >= self.max_entries
                or sum(len(v[0]) for v in self.entries.values()) + len(data) > self.max_bytes):
            return False  # pause, never evict unresolved work to make space
        self.entries[key] = (data, None)
        return True

    def resolve(self, key, day, *, durable):
        if not durable:
            return False
        self.entries[key] = (self.entries[key][0], day)
        return True

    def compact(self, day):
        self.entries = {k: v for k, v in self.entries.items()
                        if v[1] is None or day - v[1] < 30}
