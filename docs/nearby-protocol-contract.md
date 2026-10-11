# Nearby protocol contract v1

This document fixes the sender wire shape and the version 1 semantic digest used by the future canonical transfer journal described in [PR #59](https://github.com/Zerro15/vemi-desktop/pull/59). It does not enable a listener, alter Vault storage, or make a durability claim.

## Wire request

The JSON object is strict and UTF-8 encoded:

```json
{
  "protocolVersion": 1,
  "transferId": "018f0f2a-7b2c-7abc-8abc-1234567890ab",
  "digestVersion": 1,
  "payload": { "kind": "text", "text": "Hello", "title": null }
}
```

`transferId` is a canonical lowercase UUID. Nullable properties are required and use explicit `null`; omitting them is invalid. `payload` is one of:

- `{"kind":"text","text":"...","title":null|string}`
- `{"kind":"url","url":"https://...","text":null|string,"title":null|string}`

The URL must pass Vemi's existing HTTP(S) URL validation, including no credentials. Text/title are exact Unicode strings; text must be non-empty. NUL is rejected. Limits are 256 KiB for the entire JSON request, 128 KiB per text/caption, 4 KiB per URL and 1 KiB for title, measured as UTF-8 bytes. Unknown and duplicate fields are rejected. Sender identity and receiver generation come only from authenticated local context; requests have no Material ID, path, metadata map, nonce, timestamp or transport headers. The only sender metadata included in this version is the optional title.

## Digest v1 bytes

SHA-256 hashes the following bytes, with no JSON serialization involved:

1. ASCII `vemi-nearby-semantic-payload` followed by `00`.
2. Digest version as unsigned 16-bit big-endian (`0001`).
3. Payload tag: `01` for Text, `02` for Url.
4. Optional title: `00` if absent; otherwise `01`, then a 32-bit big-endian UTF-8 byte length and exact UTF-8 bytes.
5. Text: 32-bit big-endian UTF-8 byte length and exact bytes.
6. URL: same length-prefixed URL bytes, then optional caption using the same optional-string encoding.

There is no Unicode normalization, URL normalization, trimming or case folding. A composed character and its decomposed spelling have different digests. Text and URL variants always differ. The digest covers the original accepted sender payload/title and is unaffected by later Material edits. Transport nonce, timestamp, signature, JSON field order, whitespace and HTTP metadata are outside the semantic payload. Each field has an explicit tag or length, preventing ambiguous concatenation.

`TransferStatus` values are `pending_acceptance`, `saved`, `deleted` and `recovery_required`. `TransferError` has stable codes including `invalid_request`, `unsupported_protocol_version`, `unsupported_digest_version`, `payload_too_large`, `transfer_id_conflict`, `recovery_required` and `sender_not_authorized`; only invalid-request errors carry a diagnostic detail.

Unsupported protocol or digest versions fail closed. The fixed Kotlin-portable vectors include full encoded bytes and lowercase SHA-256 in [nearby-protocol-vectors.json](nearby-protocol-vectors.json); Rust tests verify both values. Future versions must add new vectors and must never reinterpret v1 bytes.

## Retry binding

The storage key is `K = (receiverGeneration, authenticatedSenderIdentity, transferId)`. Generation is a canonical UUID; sender identity is the lowercase SHA-256 fingerprint of the authenticated stable sender key. A retry with the same K, digest version and digest is the same semantic request. The same K with a different digest is `TransferIdConflict`. A different authenticated identity or generation is a different K. Binding K/digest to a Material ID and making that binding durable belongs to a later storage implementation; this contract alone does not provide at-most-once persistence.

Existing Tauri command DTOs and generated UI bindings are unchanged. This module is a separate network contract and is not registered in the command dispatcher.
