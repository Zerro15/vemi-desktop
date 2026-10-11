use serde::Deserialize;
use serde_json::Value;
use vemi_contract::nearby::{
    DigestVersion, MAX_TEXT_BYTES, PayloadDigest, ReceiverGeneration, SemanticPayload,
    SenderIdentity, TransferBinding, TransferError, TransferId, TransferKey, TransferRequest,
    TransferStatus, ValidatedTransferRequest,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Vector {
    name: String,
    request: Value,
    encoding_hex: String,
    sha256: String,
}

fn from_json(value: &Value) -> ValidatedTransferRequest {
    TransferRequest::parse_json(&serde_json::to_vec(value).unwrap()).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn key() -> TransferKey {
    TransferKey::new(
        ReceiverGeneration::parse("018f0f2a-7b2c-7abc-8abc-1234567890aa").unwrap(),
        SenderIdentity::parse("a".repeat(64)).unwrap(),
        TransferId::parse("018f0f2a-7b2c-7abc-8abc-1234567890ab").unwrap(),
    )
}

#[test]
fn frozen_kotlin_vectors_match_v1_encoding_and_sha256() {
    let vectors: Vec<Vector> = serde_json::from_str(include_str!(
        "../../../../docs/nearby-protocol-vectors.json"
    ))
    .unwrap();
    assert_eq!(vectors.len(), 2);
    for vector in vectors {
        let request = from_json(&vector.request);
        assert!(!vector.name.is_empty());
        assert_eq!(
            hex(&request.payload().encode(DigestVersion::V1).unwrap()),
            vector.encoding_hex
        );
        assert_eq!(request.payload_digest().unwrap().as_str(), vector.sha256);
    }
}

#[test]
fn json_field_order_and_whitespace_do_not_change_digest() {
    let a = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"sample","title":"Title"}}"#;
    let b = br#" { "payload" : {"title":"Title", "text":"sample", "kind":"text"}, "digestVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab", "protocolVersion":1 } "#;
    let first = TransferRequest::parse_json(a).unwrap();
    let second = TransferRequest::parse_json(b).unwrap();
    assert_eq!(
        first.payload_digest().unwrap(),
        second.payload_digest().unwrap()
    );
}

#[test]
fn payload_kind_content_and_allowed_title_metadata_are_digest_inputs() {
    let text = SemanticPayload::Text {
        text: "same".into(),
        title: None,
    };
    let url = SemanticPayload::Url {
        url: "https://example.org/same".into(),
        text: None,
        title: None,
    };
    let titled = SemanticPayload::Text {
        text: "same".into(),
        title: Some("Title".into()),
    };
    let other = SemanticPayload::Text {
        text: "different".into(),
        title: None,
    };
    let digest = |payload: &SemanticPayload| payload.digest(DigestVersion::V1).unwrap();
    assert_ne!(digest(&text), digest(&url));
    assert_ne!(digest(&text), digest(&titled));
    assert_ne!(digest(&text), digest(&other));
}

#[test]
fn nearby_title_policy_matches_material_metadata_and_counts_unicode_scalars() {
    let cases = [
        (String::new(), false, false),
        ("   ".to_owned(), false, false),
        ("\u{00a0}\u{00a0}".to_owned(), false, false),
        ("Title\ncontinued".to_owned(), false, false),
        ("Title\rcontinued".to_owned(), false, false),
        ("Title\u{2028}continued".to_owned(), false, true),
        ("Title\0continued".to_owned(), false, false),
        (" valid title ".to_owned(), true, true),
        ("x".repeat(200), true, true),
        ("x".repeat(201), false, false),
        ("😀".repeat(200), true, true),
        ("😀".repeat(201), false, false),
        ("e\u{301}".repeat(100), true, true),
        ("e\u{301}".repeat(101), false, false),
    ];

    for (title, expected_nearby_valid, expected_material_valid) in cases {
        let nearby = SemanticPayload::Text {
            text: "payload".into(),
            title: Some(title.clone()),
        }
        .validate();
        let material = vemi_core::model::Metadata {
            title: title.clone(),
            ..Default::default()
        }
        .validate();
        assert_eq!(
            nearby.is_ok(),
            expected_nearby_valid,
            "Nearby title {title:?}"
        );
        assert_eq!(
            material.is_ok(),
            expected_material_valid,
            "Material title {title:?}"
        );
        assert!(
            !nearby.is_ok() || material.is_ok(),
            "Nearby passed invalid Material title {title:?}"
        );
    }

    let two_hundred_emoji = "😀".repeat(200);
    assert_eq!(two_hundred_emoji.len(), 800);
    let accepted = SemanticPayload::Text {
        text: "payload".into(),
        title: Some(two_hundred_emoji),
    };
    assert!(accepted.digest(DigestVersion::V1).is_ok());

    let with_spaces = SemanticPayload::Text {
        text: "payload".into(),
        title: Some(" title ".into()),
    };
    let trimmed = SemanticPayload::Text {
        text: "payload".into(),
        title: Some("title".into()),
    };
    assert_ne!(
        with_spaces.digest(DigestVersion::V1).unwrap(),
        trimmed.digest(DigestVersion::V1).unwrap()
    );
}

#[test]
fn public_payload_digest_revalidates_and_raw_wire_request_has_no_storage_path() {
    let invalid = SemanticPayload::Text {
        text: "payload".into(),
        title: Some("\n".into()),
    };
    assert!(matches!(
        invalid.digest(DigestVersion::V1),
        Err(TransferError::InvalidRequest(_))
    ));

    assert!(matches!(
        TransferRequest::parse_json(
            r#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"payload","title":"\n"}}"#.as_bytes()
        ),
        Err(TransferError::InvalidRequest(_))
    ));
}

#[test]
fn invalid_utf8_unknown_fields_and_duplicate_keys_are_rejected() {
    assert!(matches!(
        TransferRequest::parse_json(b"\xff"),
        Err(TransferError::InvalidRequest(_))
    ));
    let unknown = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","title":null,"path":"C:/secret"}}"#;
    assert!(matches!(
        TransferRequest::parse_json(unknown),
        Err(TransferError::InvalidRequest(_))
    ));
    let injected = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"materialId":"internal","payload":{"kind":"text","text":"x","title":null}}"#;
    assert!(matches!(
        TransferRequest::parse_json(injected),
        Err(TransferError::InvalidRequest(_))
    ));
    let duplicate = br#"{"protocolVersion":1,"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","title":null}}"#;
    assert!(matches!(
        TransferRequest::parse_json(duplicate),
        Err(TransferError::InvalidRequest(_))
    ));
    let duplicate_payload = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","text":"y","title":null}}"#;
    assert!(matches!(
        TransferRequest::parse_json(duplicate_payload),
        Err(TransferError::InvalidRequest(_))
    ));
    let missing_nullable_field = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x"}}"#;
    assert!(matches!(
        TransferRequest::parse_json(missing_nullable_field),
        Err(TransferError::InvalidRequest(_))
    ));
    let transport_nonce = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"nonce":"ignored","payload":{"kind":"text","text":"x","title":null}}"#;
    assert!(matches!(
        TransferRequest::parse_json(transport_nonce),
        Err(TransferError::InvalidRequest(_))
    ));
}

#[test]
fn oversized_and_invalid_semantic_values_are_rejected() {
    let request = format!(
        r#"{{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{{"kind":"text","text":"{}","title":null}}}}"#,
        "x".repeat(MAX_TEXT_BYTES + 1)
    );
    assert_eq!(
        TransferRequest::parse_json(request.as_bytes()),
        Err(TransferError::PayloadTooLarge)
    );
    assert_eq!(
        TransferRequest::parse_json(&vec![b' '; 256 * 1024 + 1]),
        Err(TransferError::PayloadTooLarge)
    );
    let file_url = SemanticPayload::Url {
        url: "file:///C:/private.txt".into(),
        text: None,
        title: None,
    };
    assert!(matches!(
        file_url.validate(),
        Err(TransferError::InvalidRequest(_))
    ));
    let oversized_url = SemanticPayload::Url {
        url: format!("https://example.com/{}", "x".repeat(4 * 1024)),
        text: None,
        title: None,
    };
    assert_eq!(
        oversized_url.validate(),
        Err(TransferError::PayloadTooLarge)
    );
}

#[test]
fn unicode_is_exact_utf8_without_normalization() {
    let composed = SemanticPayload::Text {
        text: "é".into(),
        title: None,
    };
    let decomposed = SemanticPayload::Text {
        text: "e\u{301}".into(),
        title: None,
    };
    assert_ne!(
        composed.digest(DigestVersion::V1).unwrap(),
        decomposed.digest(DigestVersion::V1).unwrap()
    );
    let emoji = SemanticPayload::Text {
        text: "👩🏽‍💻".into(),
        title: None,
    };
    assert!(emoji.encode(DigestVersion::V1).is_ok());
}

#[test]
fn version_and_transfer_id_conflicts_are_explicit() {
    let request = TransferRequest::parse_json(br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","title":null}}"#).unwrap();
    assert_eq!(
        request.payload().digest(DigestVersion::from_raw(2)),
        Err(TransferError::UnsupportedDigestVersion)
    );
    let wrong_version = br#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":2,"payload":{"kind":"text","text":"x","title":null}}"#;
    assert_eq!(
        TransferRequest::parse_json(wrong_version),
        Err(TransferError::UnsupportedDigestVersion)
    );

    let digest = request.payload_digest().unwrap();
    let binding = TransferBinding {
        key: key(),
        digest_version: DigestVersion::V1,
        digest: digest.clone(),
    };
    assert_eq!(
        binding.verify_retry(&key(), &digest, DigestVersion::V1),
        Ok(())
    );
    let changed = SemanticPayload::Text {
        text: "y".into(),
        title: None,
    }
    .digest(DigestVersion::V1)
    .unwrap();
    assert_eq!(
        binding.verify_retry(&key(), &changed, DigestVersion::V1),
        Err(TransferError::TransferIdConflict)
    );
    assert_eq!(
        binding.verify_retry(&key(), &digest, DigestVersion::from_raw(2)),
        Err(TransferError::UnsupportedDigestVersion)
    );
}

#[test]
fn encoding_length_prefixes_prevent_ambiguous_concatenation() {
    let first = SemanticPayload::Text {
        title: Some("a".into()),
        text: "bc".into(),
    };
    let second = SemanticPayload::Text {
        title: Some("ab".into()),
        text: "c".into(),
    };
    assert_ne!(
        first.encode(DigestVersion::V1).unwrap(),
        second.encode(DigestVersion::V1).unwrap()
    );
}

#[test]
fn sender_context_scopes_key_and_transfer_status_is_stable() {
    let request = TransferRequest::parse_json(r#"{"protocolVersion":1,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","title":null}}"#.as_bytes()).unwrap();
    let generation = ReceiverGeneration::parse("018f0f2a-7b2c-7abc-8abc-1234567890aa").unwrap();
    let first = request.transfer_key(
        generation.clone(),
        SenderIdentity::parse("a".repeat(64)).unwrap(),
    );
    let second = request.transfer_key(generation, SenderIdentity::parse("b".repeat(64)).unwrap());
    assert_ne!(first, second);
    assert_eq!(
        serde_json::to_string(&TransferStatus::PendingAcceptance).unwrap(),
        "\"pending_acceptance\""
    );
    assert_eq!(
        serde_json::to_string(&TransferStatus::RecoveryRequired).unwrap(),
        "\"recovery_required\""
    );
    assert!(serde_json::from_str::<PayloadDigest>("\"not-a-hash\"").is_err());
    assert_eq!(
        serde_json::to_string(&TransferError::TransferIdConflict).unwrap(),
        "{\"code\":\"transfer_id_conflict\"}"
    );
    let unsupported_protocol = br#"{"protocolVersion":2,"transferId":"018f0f2a-7b2c-7abc-8abc-1234567890ab","digestVersion":1,"payload":{"kind":"text","text":"x","title":null}}"#;
    assert_eq!(
        TransferRequest::parse_json(unsupported_protocol),
        Err(TransferError::UnsupportedProtocolVersion)
    );
}
