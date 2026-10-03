"""Executable protocol model. No sockets, credentials, filesystem vault or product imports.

Durable dictionaries model atomic transactions, NOT an implementation of their durability.
All identifiers, time and network scheduling are functions of the explicit run seed.
"""
from __future__ import annotations

import copy
import hashlib
import heapq
import json
import random
import re
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone


def clone(value):
    return copy.deepcopy(value)


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":"),
                                     ensure_ascii=False, allow_nan=False).encode()).hexdigest()


def blob_hash(data):
    return hashlib.sha256(data).hexdigest()


def canonical(body="", original=None):
    return dict(kind="file" if original else "text", body=body, url=None,
                metadata={"title": body[:40], "tags": []}, confirmed_memory=None,
                derived_entities=[], original=clone(original), deleted_at=None)


def stamp(tick):
    return (datetime(2026, 10, 2, tzinfo=timezone.utc) + timedelta(seconds=tick)).isoformat()


def envelope(mid, did, revision, data, now):
    return dict(schema_version=1, material_id=mid, device_id=did, revision=revision,
                created_at=stamp(0), updated_at=stamp(now), data=clone(data), analysis=None,
                storage_permissions={"sync_allowed": True, "cloud_ai_allowed": False, "epoch": 0},
                hashes={"canonical_sha256": digest(data)})


def valid_envelope(e):
    try:
        uuid.UUID(e["material_id"])
        uuid.UUID(e["device_id"])
        d = e["data"]
        original = d["original"]
        policy = e["storage_permissions"]
        memory = d["confirmed_memory"]
        return (set(e) == {"schema_version", "material_id", "device_id", "revision", "created_at",
                         "updated_at", "data", "analysis", "storage_permissions", "hashes"}
                and type(e["schema_version"]) is int and e["schema_version"] == 1
                and type(e["revision"]) is int
                and 0 < e["revision"] <= 2**53 - 1 and e["analysis"] is None
                and utc_timestamp(e["created_at"]) and utc_timestamp(e["updated_at"])
                and set(policy) == {"sync_allowed", "cloud_ai_allowed", "epoch"}
                and type(policy["sync_allowed"]) is bool and type(policy["cloud_ai_allowed"]) is bool
                and type(policy["epoch"]) is int and 0 < policy["epoch"] <= 2**53 - 1
                and set(e["hashes"]) == {"canonical_sha256"}
                and d["kind"] in {"text", "url", "pdf", "image", "file"}
                and set(d) == set(canonical())
                and isinstance(d["body"], str) and len(d["body"]) <= 1_000_000
                and (d["url"] is None or (isinstance(d["url"], str)
                     and d["url"].startswith(("https://", "http://"))))
                and valid_metadata(d["metadata"])
                and (d["deleted_at"] is None or utc_timestamp(d["deleted_at"]))
                and (memory is None or (set(memory) <= {"text", "metadata", "confirmed_at"}
                     and isinstance(memory["text"], str) and len(memory["text"]) <= 1_000_000
                     and ("metadata" not in memory or valid_metadata(memory["metadata"]))
                     and ("confirmed_at" not in memory or utc_timestamp(memory["confirmed_at"]))))
                and isinstance(d["derived_entities"], list) and len(d["derived_entities"]) <= 128
                and all(valid_action(a, e["material_id"]) for a in d["derived_entities"])
                and ((d["kind"] in {"pdf", "image", "file"}) == (original is not None))
                and (d["kind"] == "url" or d["url"] is None)
                and (d["kind"] != "url" or d["url"] is not None)
                and (original is None or (set(original) == {"sha256", "size", "mime", "name"}
                     and type(original["size"]) is int and 0 <= original["size"] <= 32 * 1024 * 1024
                     and isinstance(original["mime"], str) and 0 < len(original["mime"]) <= 200
                     and isinstance(original["name"], str) and 0 < len(original["name"]) <= 255
                     and re.fullmatch("[0-9a-f]{64}", original["sha256"])))
                and e["hashes"]["canonical_sha256"] == digest(d))
    except (KeyError, ValueError, TypeError, AttributeError):
        return False


def utc_timestamp(value):
    return isinstance(value, str) and datetime.fromisoformat(value).utcoffset() == timedelta(0)


def valid_metadata(m):
    return (isinstance(m, dict) and {"title", "tags"} <= set(m) <= {"title", "tags", "category", "project"}
            and isinstance(m["title"], str) and len(m["title"]) <= 200
            and isinstance(m["tags"], list) and len(m["tags"]) <= 128
            and all(isinstance(t, str) and len(t) <= 120 for t in m["tags"])
            and all(m.get(k) is None or (isinstance(m[k], str) and len(m[k]) <= 120)
                    for k in ("category", "project")))


def valid_action(a, mid):
    return (isinstance(a, dict) and set(a) == {"id", "source_material_id", "kind", "title"}
            and bool(uuid.UUID(a["id"])) and a["source_material_id"] == mid
            and a["kind"] in {"task", "event", "note"}
            and isinstance(a["title"], str) and len(a["title"]) <= 200)


@dataclass
class Record:
    data: dict
    local_revision: int = 1
    base_revision: int = 0
    dirty: bool = True
    sync: bool = False
    ai: bool = False
    epoch: int = 0


@dataclass(order=True)
class Packet:
    due: int
    serial: int
    source: str = field(compare=False)
    target: str = field(compare=False)
    kind: str = field(compare=False)
    payload: dict = field(compare=False)
    auth: tuple = field(compare=False)


class Server:
    def __init__(self, sim):
        self.sim = sim
        self.devices = {}  # device -> (owner, incarnation, active)
        self.records = {}  # (owner, material) -> immutable committed envelope
        self.feed = {}  # owner -> ordered accepted changes, sequence starts at 1
        self.idempotency = {}
        self.policies = {}  # (owner, device, material) -> (epoch, sync, cloud AI)
        self.acks = {}
        self.issued_cursors = {}  # highest read cursor issued to this credential incarnation
        self.floor = {}
        self.snapshots = {}
        self.sessions = {}
        self.blobs = {}  # (owner, sha256) -> bytes
        self.ai_queue = []
        self.ai_completed = []
        self.ai_keys = set()

    def register(self, did, owner, incarnation):
        self.devices[did] = (owner, incarnation, True)
        self.issued_cursors[did] = 0
        self.acks[did] = 0
        self.feed.setdefault(owner, [])

    def revoke(self, did):
        owner, incarnation, _ = self.devices[did]
        self.devices[did] = (owner, incarnation, False)

    def authenticate(self, auth):
        owner, did, incarnation = auth
        return self.devices.get(did) == (owner, incarnation, True)

    def allowed(self, auth, mid, epoch, purpose):
        if not self.authenticate(auth):
            return False
        p = self.policies.get((auth[0], auth[1], mid))
        return bool(p and p[0] == epoch and p[1 if purpose == "sync" else 2] is True)

    def handle(self, p):
        if not self.authenticate(p.auth):
            self.reply(p, {"error": "device_revoked"})
            return
        owner, did, _ = p.auth
        q = p.payload
        if p.kind == "policy":
            try:
                valid = (set(q) == {"mid", "epoch", "sync", "ai"}
                         and bool(uuid.UUID(q["mid"]))
                         and type(q["epoch"]) is int and 0 < q["epoch"] <= 2**53 - 1
                         and type(q["sync"]) is bool and type(q["ai"]) is bool)
            except (KeyError, TypeError, ValueError, AttributeError):
                valid = False
            if not valid:
                self.reply(p, {"error": "invalid_contract"})
                return
            key = (owner, did, q["mid"])
            old = self.policies.get(key, (-1, False, False))
            incoming = (q["epoch"], q["sync"], q["ai"])
            if incoming[0] > old[0]:
                self.policies[key] = incoming
            elif incoming[0] == old[0] and incoming != old:
                self.reply(p, {"error": "epoch_reuse"})
                return
            current = self.policies[key]
            self.reply(p, {"mid": q["mid"], "epoch": current[0], "sync": current[1], "ai": current[2]})
            return
        if p.kind == "push":
            result = self.push(p.auth, q)
        elif p.kind == "pull":
            log = self.feed[owner]
            if q["cursor"] < self.floor.get(owner, 0):
                result = {"error": "cursor_expired"}
            else:
                entries = log[q["cursor"]:q["cursor"] + q["limit"]]
                visible = [e for e in entries if e["envelope"]["material_id"] not in q.get("exclude", [])]
                result = dict(start=q["cursor"], entries=clone(visible),
                              cursor=q["cursor"] + len(entries))
                self.issued_cursors[did] = max(self.issued_cursors[did], result["cursor"])
        elif p.kind == "snapshot":
            token = q.get("token")
            if token is None:
                token = self.sim.new_id("snapshot")
                rows = [clone(e) for (o, _), e in sorted(self.records.items()) if o == owner]
                self.snapshots[token] = (owner, did, len(self.feed[owner]), rows)
            snap_owner, snap_did, watermark, rows = self.snapshots[token]
            if (owner, did) != (snap_owner, snap_did):
                result = {"error": "not_found"}
            else:
                start = q.get("offset", 0)
                page = rows[start:start + q["limit"]]
                visible = [e for e in page if e["material_id"] not in q.get("exclude", [])]
                result = dict(token=token, start=start, offset=start + len(page),
                              entries=clone(visible), done=start + len(page) == len(rows),
                              watermark=watermark)
                if result["done"]:
                    self.issued_cursors[did] = max(self.issued_cursors[did], watermark)
        elif p.kind == "ack":
            # Cannot acknowledge the future; duplicates never move backwards.
            if type(q["cursor"]) is not int or not 0 <= q["cursor"] <= self.issued_cursors[did]:
                self.reply(p, {"error": "invalid_cursor"})
                return
            self.acks[did] = max(self.acks.get(did, 0), q["cursor"])
            return
        elif p.kind == "file_init":
            result = self.file_init(p.auth, q)
        elif p.kind == "file_put":
            result = self.file_put(p.auth, q)
        elif p.kind == "file_get":
            mid = q["mid"]
            e = self.records.get((owner, mid))
            if not self.allowed(p.auth, mid, q["epoch"], "sync"):
                result = {"error": "permission"}
            elif not e or e["data"]["deleted_at"] is not None or not e["data"]["original"]:
                result = {"error": "not_found"}
            else:
                h = e["data"]["original"]["sha256"]
                result = dict(mid=mid, sha256=h, data=self.blobs.get((owner, h)))
        elif p.kind == "ai":
            current = self.records.get((owner, q["mid"]))
            if (not self.allowed(p.auth, q["mid"], q["epoch"], "ai")
                    or (current and current["data"]["deleted_at"] is not None)):
                result = {"error": "permission"}
            else:
                key = (owner, did, q["request_id"])
                if key not in self.ai_keys:
                    self.ai_keys.add(key)
                    self.ai_queue.append((p.auth, clone(q)))
                result = {"queued": True}
        else:
            result = {"error": "unsupported"}
        self.reply(p, result)

    def reply(self, p, result):
        self.sim.emit("server", p.source, "response", dict(kind=p.kind, request=p.payload,
                                                          result=result), p.auth)

    def push(self, auth, q):
        try:
            if (set(q) != {"schema_version", "change_id", "base_revision", "epoch", "envelope"}
                    or type(q["schema_version"]) is not int or q["schema_version"] != 1
                    or type(q["base_revision"]) is not int or not 0 <= q["base_revision"] < 2**53 - 1
                    or type(q["epoch"]) is not int or not 0 < q["epoch"] <= 2**53 - 1):
                return {"error": "invalid_contract"}
            uuid.UUID(q["change_id"])
            mid = q["envelope"]["material_id"]
            fingerprint = digest(q)
        except (TypeError, ValueError, KeyError, AttributeError):
            return {"error": "invalid_contract"}
        e = q["envelope"]
        # After a Material grant is withdrawn, outcome lookup must not disclose
        # envelope/conflict content. Device revoke is rejected by handle() earlier.
        key = (auth[0], auth[1], q["change_id"])
        if key in self.idempotency:
            previous_hash, response = self.idempotency[key]
            if previous_hash != fingerprint:
                return {"error": "key_reuse"}
            if not self.allowed(auth, mid, q["epoch"], "sync"):
                head = response.get("envelope") or response.get("current")
                return dict(receipt_only=True, change_id=q["change_id"],
                            outcome=response.get("error", "accepted"),
                            revision=head["revision"] if head else 0)
            return clone(response)
        if (q["schema_version"] != 1 or not valid_envelope(e)
                or e["device_id"] != auth[1] or e["revision"] != q["base_revision"] + 1
                or e["storage_permissions"]["epoch"] != q["epoch"]
                or e["storage_permissions"]["sync_allowed"] is not True):
            return {"error": "invalid_contract"}
        if not self.allowed(auth, mid, q["epoch"], "sync"):
            return {"error": "permission"}
        if e["storage_permissions"]["cloud_ai_allowed"] != self.policies[(auth[0], auth[1], mid)][2]:
            return {"error": "invalid_contract"}
        current = self.records.get((auth[0], mid))
        revision = current["revision"] if current else 0
        if current and e["created_at"] != current["created_at"]:
            return {"error": "immutable_creation"}
        if q["base_revision"] != revision:
            response = dict(error="conflict", change_id=q["change_id"], current=clone(current))
        elif current and current["data"]["deleted_at"] is not None:
            response = dict(error="tombstoned", change_id=q["change_id"], current=clone(current))
        else:
            self.records[(auth[0], mid)] = clone(e)
            log = self.feed[auth[0]]
            log.append(dict(seq=len(log) + 1, envelope=clone(e), change_id=q["change_id"]))
            response = dict(change_id=q["change_id"], envelope=clone(e), seq=len(log))
        self.idempotency[key] = (fingerprint, clone(response))
        return response

    def file_init(self, auth, q):
        owner, did, _ = auth
        e = self.records.get((owner, q["mid"]))
        if not self.allowed(auth, q["mid"], q["epoch"], "sync"):
            return {"error": "permission"}
        if not e or e["data"]["deleted_at"] is not None or e["data"]["original"] != q["original"]:
            return {"error": "stale_reference"}
        h = q["original"]["sha256"]
        # Session ID binds all fields. Repeated init resumes the same bounded upload.
        sid = digest([owner, did, q["mid"], q["epoch"], q["original"]])
        self.sessions[sid] = (auth, clone(q))
        return dict(session=sid, present=(owner, h) in self.blobs)

    def file_put(self, auth, q):
        if q["session"] not in self.sessions:
            return {"error": "session_expired"}
        session_auth, init = self.sessions[q["session"]]
        if session_auth != auth or not self.allowed(auth, init["mid"], init["epoch"], "sync"):
            return {"error": "permission"}
        current = self.records.get((auth[0], init["mid"]))
        if (not current or current["data"]["deleted_at"] is not None
                or current["data"]["original"] != init["original"]):
            return {"error": "stale_reference"}
        data, original = q["data"], init["original"]
        if len(data) != original["size"] or blob_hash(data) != original["sha256"]:
            return {"error": "integrity"}
        self.blobs[(auth[0], original["sha256"])] = data
        return {"stored": True}

    def run_ai(self):
        jobs, self.ai_queue = self.ai_queue, []
        for auth, q in jobs:
            current = self.records.get((auth[0], q["mid"]))
            if (self.allowed(auth, q["mid"], q["epoch"], "ai")
                    and not (current and current["data"]["deleted_at"] is not None)):
                self.ai_completed.append((auth, q))


class Device:
    def __init__(self, sim, name, owner="owner"):
        self.sim, self.name, self.owner = sim, name, owner
        self.id = sim.new_id("device")
        self.incarnation = sim.new_id("incarnation")
        self.online, self.running = True, True
        self.vault = {}  # durable Markdown canonical snapshots (abstract)
        self.originals = {}  # durable bytes, indexed by content hash in this model
        self.index = {}  # disposable SQLite projection
        self.analysis = {}  # rebuildable recommendations, never canonical
        self.outbox = {}  # durable .sync-state journal, NOT the disposable index
        self.conflicts = {}  # durable explicit recovery candidates
        self.cloud = {}
        self.exposed = set()
        self.cursor = 0
        self.bootstrap = None
        self.accept_bootstrap = True  # explicit account-sync/bootstrap choice in the harness
        self.events = []
        self.file_sessions = {}
        sim.server.register(self.id, owner, self.incarnation)

    @property
    def auth(self):
        return (self.owner, self.id, self.incarnation)

    def create(self, body="text", sync=False, ai=False, original=None, mid=None):
        mid = mid or self.sim.new_id("material")
        if mid in self.vault:
            raise ValueError("duplicate local material")
        desc = None
        if original is not None:
            h = blob_hash(original)
            desc = dict(sha256=h, size=len(original), mime="application/octet-stream", name="fixture.bin")
            self.originals[h] = original
        self.vault[mid] = Record(canonical(body, desc))
        self.set_policy(mid, sync, ai)
        self.rebuild_index()
        return mid

    def set_policy(self, mid, sync, ai):
        if type(sync) is not bool or type(ai) is not bool:
            raise ValueError("policy flags must be booleans")
        r = self.vault[mid]
        if sync and not r.sync and mid in self.exposed:
            self.bootstrap = {"offset": 0}  # paused feed entries were skipped
        r.epoch += 1
        r.local_revision += 1  # existing Desktop policy updates are CAS mutations
        r.sync, r.ai = sync, ai
        # Cancel unsent old requests; sent ones retain their stable receipt identity.
        for cid, q in list(self.outbox.items()):
            if q["envelope"]["material_id"] == mid and not q["sent"]:
                del self.outbox[cid]
        if sync and r.dirty:
            self.queue(mid)

    def edit(self, mid, **fields):
        r = self.vault[mid]
        r.data.update(clone(fields))
        r.local_revision += 1
        r.dirty = True
        if r.sync:
            self.queue(mid)
        self.rebuild_index()

    def delete(self, mid):
        self.edit(mid, deleted_at=stamp(self.sim.tick + 1))

    def reanalyze(self, mid, recommendation):
        self.analysis[mid] = clone(recommendation)

    def queue(self, mid):
        r = self.vault[mid]
        pending = [q for q in self.outbox.values() if q["envelope"]["material_id"] == mid]
        # One in-flight identity per Material. Later local edits survive its receipt.
        if any(q["sent"] for q in pending):
            return
        for cid, q in list(self.outbox.items()):
            if q["envelope"]["material_id"] == mid:
                del self.outbox[cid]
        cid = self.sim.new_id("change")
        e = envelope(mid, self.id, r.base_revision + 1, r.data, self.sim.tick)
        e["storage_permissions"] = dict(sync_allowed=r.sync, cloud_ai_allowed=r.ai, epoch=r.epoch)
        self.outbox[cid] = dict(schema_version=1, change_id=cid, base_revision=r.base_revision,
                               epoch=r.epoch, envelope=e, sent=False)

    def emit(self, kind, q, mid=None, purpose="sync"):
        if not self.online or not self.running:
            return False
        if mid is not None:
            r = self.vault[mid]
            if not (r.sync if purpose == "sync" else r.ai):
                return False
            self.exposed.add(mid)
            self.sim.transmissions.append(dict(device=self.name, mid=mid, kind=kind,
                                               sync=r.sync, ai=r.ai, purpose=purpose))
        self.sim.emit(self.name, "server", kind, q, self.auth)
        return True

    def publish_policies(self):
        for mid, r in self.vault.items():
            if r.sync or r.ai or mid in self.exposed:
                # Denial control reveals only an already exposed opaque ID, never body.
                self.emit("policy", dict(mid=mid, epoch=r.epoch, sync=r.sync, ai=r.ai))

    def push(self):
        self.publish_policies()
        for q in list(self.outbox.values()):
            wire = {k: clone(v) for k, v in q.items() if k != "sent"}
            if self.emit("push", wire, q["envelope"]["material_id"]):
                q["sent"] = True

    def pull(self, limit=2):
        if not self.accept_bootstrap:
            return
        exclude = sorted(mid for mid in self.exposed if not self.vault[mid].sync)
        if self.bootstrap is not None:
            self.emit("snapshot", dict(**self.bootstrap, limit=limit, exclude=exclude))
        else:
            self.emit("pull", dict(cursor=self.cursor, limit=limit, exclude=exclude))

    def preserve(self, key, candidate, current, reason):
        self.conflicts[key] = dict(candidate=clone(candidate), current=clone(current), reason=reason)
        self.events.append(reason)

    def apply_remote(self, e):
        mid = e["material_id"]
        r = self.vault.get(mid)
        if r and not r.sync:
            return  # remote snapshot never becomes local-only truth
        known = self.cloud.get(mid)
        if known and known["revision"] >= e["revision"]:
            return
        self.cloud[mid] = clone(e)
        if r is None:
            self.vault[mid] = Record(clone(e["data"]), base_revision=e["revision"],
                                     dirty=False, sync=False, epoch=1)
            self.exposed.add(mid)
        else:
            # Keep unacknowledged work in Markdown. A conflict receipt records both branches.
            if not r.dirty:
                r.data = clone(e["data"])
                r.base_revision = max(r.base_revision, e["revision"])
                r.local_revision += 1

    def receive(self, p):
        q, result, kind = p.payload["request"], p.payload["result"], p.payload["kind"]
        if kind in {"pull", "snapshot"} and not self.accept_bootstrap:
            # Consent can be withdrawn after issuing a read but before its response.
            # Do not populate a vault or advance its cursor after that local decision.
            return
        if kind == "push":
            cid = q["change_id"]
            if cid not in self.outbox:
                return
            mid = q["envelope"]["material_id"]
            r = self.vault[mid]
            if result.get("receipt_only"):
                # Keep outcome durable without applying content after a denied grant.
                del self.outbox[cid]
                if result["outcome"] == "accepted":
                    r.base_revision = max(r.base_revision, result["revision"])
                    if r.data == q["envelope"]["data"]:
                        r.dirty = False
                    if r.sync and r.dirty:
                        self.queue(mid)
                else:
                    self.preserve(cid, q["envelope"], None, "paused_conflict")
                if r.sync:
                    self.bootstrap = {"offset": 0}
                self.rebuild_index()
                return
            error = result.get("error")
            if error in {"conflict", "tombstoned"}:
                self.preserve(cid, q["envelope"], result["current"], error)
                # Preserve a later local edit too, if it differs from the submitted branch.
                if r.data != q["envelope"]["data"]:
                    self.preserve(cid + ":working", r.data, result["current"], "working_conflict")
                del self.outbox[cid]
                if r.sync and result["current"]:
                    current = result["current"]
                    # A delayed receipt must not rewind an already observed server head.
                    known = self.cloud.get(mid)
                    if known and known["revision"] > current["revision"]:
                        current = known
                    r.data, r.base_revision, r.dirty = clone(current["data"]), current["revision"], False
                    self.cloud[mid] = clone(current)
                    r.local_revision += 1
            elif error:
                self.events.append(error)
                # Old epoch request will never succeed; preserve it for explicit recovery.
                if error == "permission" and q["epoch"] != r.epoch:
                    self.preserve(cid, q["envelope"], None, "revoked_pending")
                    del self.outbox[cid]
                    if r.sync and r.dirty:
                        self.queue(mid)
            else:
                del self.outbox[cid]
                e = result["envelope"]
                r.base_revision = max(r.base_revision, e["revision"])
                if r.data == e["data"]:
                    r.dirty = False
                if r.sync:
                    self.apply_remote(e)
                    # A newer head may have arrived before this old receipt.
                    known = self.cloud.get(mid)
                    if not r.dirty and known and known["revision"] > r.base_revision:
                        r.data, r.base_revision = clone(known["data"]), known["revision"]
                    if r.dirty:
                        self.queue(mid)
        elif kind == "pull":
            if result.get("error") == "cursor_expired":
                self.bootstrap = {"offset": 0}
            elif not result.get("error") and result["start"] == self.cursor:
                # Atomic durable page application + cursor; ack is independently retryable.
                for item in result["entries"]:
                    self.apply_remote(item["envelope"])
                self.cursor = result["cursor"]
                self.emit("ack", {"cursor": self.cursor})
        elif kind == "snapshot" and not result.get("error") and self.bootstrap is not None:
            if (result["start"] != self.bootstrap["offset"]
                    or ("token" in self.bootstrap and self.bootstrap["token"] != result["token"])):
                return
            for e in result["entries"]:
                self.apply_remote(e)
            if result["done"]:
                self.cursor = max(self.cursor, result["watermark"])
                self.bootstrap = None
            else:
                self.bootstrap = {"token": result["token"], "offset": result["offset"]}
        elif kind == "file_init" and not result.get("error"):
            self.file_sessions[q["mid"]] = result
        elif kind == "file_get" and not result.get("error"):
            r = self.vault[result["mid"]]
            data = result["data"]
            original = r.data["original"]
            if (r.sync and original and original["sha256"] == result["sha256"]
                    and data is not None and len(data) == original["size"]
                    and blob_hash(data) == original["sha256"]):
                self.originals[result["sha256"]] = data
            elif data is None:
                self.events.append("server_missing_file")
        self.rebuild_index()

    def file_init(self, mid):
        r = self.vault[mid]
        self.emit("file_init", dict(mid=mid, epoch=r.epoch, original=r.data["original"]), mid)

    def file_put(self, mid, interrupt=False):
        r = self.vault[mid]
        session = self.file_sessions[mid]
        if session["present"]:
            return
        data = self.originals[r.data["original"]["sha256"]]
        if interrupt:
            data = data[:len(data) // 2]
        self.emit("file_put", dict(session=session["session"], data=data), mid)

    def file_get(self, mid):
        r = self.vault[mid]
        self.emit("file_get", dict(mid=mid, epoch=r.epoch), mid)

    def request_ai(self, mid):
        r = self.vault[mid]
        if r.data["deleted_at"] is not None:
            return
        self.emit("ai", dict(mid=mid, epoch=r.epoch, request_id=self.sim.new_id("ai"),
                             content=r.data["body"]), mid, "ai")

    def rebuild_index(self):
        self.index = {mid: clone(r.data) for mid, r in self.vault.items()}

    def crash(self):
        self.running = False
        self.index.clear()

    def restart(self):
        self.running = True
        self.rebuild_index()


class Simulation:
    def __init__(self, seed, devices=2):
        if not 2 <= devices <= 5:
            raise ValueError("2–5 devices required")
        self.seed, self.rng = seed, random.Random(seed)
        self.tick = self.serial = self.counter = 0
        self.drop = self.duplicate = 0.0
        self.latency = 0
        self.packets = []
        self.transmissions = []
        self.trace = []
        self.server = Server(self)
        self.devices = {chr(65 + i): Device(self, chr(65 + i)) for i in range(devices)}

    def new_id(self, kind):
        self.counter += 1
        return str(uuid.uuid5(uuid.NAMESPACE_URL, f"vemi-sim:{self.seed}:{kind}:{self.counter}"))

    def emit(self, source, target, kind, payload, auth):
        if self.rng.random() < self.drop:
            self.trace.append((self.tick, "drop", source, target, kind))
            return
        copies = 2 if self.rng.random() < self.duplicate else 1
        for _ in range(copies):
            self.serial += 1
            due = self.tick + self.rng.randint(0, self.latency)
            heapq.heappush(self.packets, Packet(due, self.serial, source, target, kind, clone(payload), auth))

    def step(self):
        if not self.packets:
            return
        before = {(d.name, mid): (r.local_revision, r.base_revision)
                  for d in self.devices.values() for mid, r in d.vault.items()}
        p = heapq.heappop(self.packets)
        self.tick = max(self.tick, p.due)
        self.trace.append((self.tick, "deliver", p.source, p.target, p.kind))
        if p.target == "server":
            self.server.handle(p)
        else:
            d = self.devices[p.target]
            if d.online and d.running:
                d.receive(p)
        for d in self.devices.values():
            for mid, r in d.vault.items():
                previous_local, previous_base = before.get((d.name, mid), (0, 0))
                assert r.local_revision >= previous_local, (self.seed, "local revision regressed")
                assert r.base_revision >= previous_base, (self.seed, "remote revision regressed")

    def drain(self):
        while self.packets:
            self.step()

    def heal(self, rounds=20):
        self.drop = self.duplicate = 0.0
        self.latency = 0
        for d in self.devices.values():
            d.online = True
            d.restart()
        for _ in range(rounds):
            for d in self.devices.values():
                d.push()
                d.pull()
            self.drain()

    def assert_invariants(self):
        for t in self.transmissions:
            assert t["sync"] if t["purpose"] == "sync" else t["ai"], (self.seed, t)
        for log in self.server.feed.values():
            revisions = {}
            for seq, event in enumerate(log, 1):
                e = event["envelope"]
                assert event["seq"] == seq
                assert e["revision"] == revisions.get(e["material_id"], 0) + 1
                revisions[e["material_id"]] = e["revision"]
        for d in self.devices.values():
            for cid, q in d.outbox.items():
                assert cid == q["change_id"]
            for mid, r in d.vault.items():
                assert r.local_revision >= 1 and r.base_revision >= 0
