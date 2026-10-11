//! Versioned Nearby wire contract and semantic payload digest.
//!
//! This module deliberately does not participate in the existing Tauri command
//! dispatcher. The authenticated transport must supply receiver generation and
//! sender identity; neither value is accepted from a sender request.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use sha2::{Digest, Sha256};
use std::fmt;
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 1;
pub const DIGEST_VERSION_1: u16 = 1;
pub const MAX_REQUEST_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_BYTES: usize = 128 * 1024;
pub const MAX_URL_BYTES: usize = 4 * 1024;
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_TITLE_BYTES: usize = MAX_TITLE_CHARS * 4;

const DIGEST_DOMAIN: &[u8] = b"vemi-nearby-semantic-payload\0";

macro_rules! string_id {
    ($name:ident, $valid:expr, $description:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn parse(value: impl Into<String>) -> Result<Self, TransferError> {
                let value = value.into();
                if ($valid)(&value) {
                    Ok(Self(value))
                } else {
                    Err(TransferError::InvalidRequest($description.into()))
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::parse(value).map_err(de::Error::custom)
            }
        }
    };
}

fn is_canonical_uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

string_id!(
    ReceiverGeneration,
    is_canonical_uuid,
    "Неверное поколение приёмника"
);
string_id!(TransferId, is_canonical_uuid, "Неверный transfer ID");
string_id!(
    SenderIdentity,
    is_sha256_hex,
    "Неверная identity отправителя"
);

/// Internal retry scope. Build it from authenticated connection context.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TransferKey {
    receiver_generation: ReceiverGeneration,
    sender_identity: SenderIdentity,
    transfer_id: TransferId,
}

impl TransferKey {
    pub fn new(
        receiver_generation: ReceiverGeneration,
        sender_identity: SenderIdentity,
        transfer_id: TransferId,
    ) -> Self {
        Self {
            receiver_generation,
            sender_identity,
            transfer_id,
        }
    }

    pub fn receiver_generation(&self) -> &ReceiverGeneration {
        &self.receiver_generation
    }
    pub fn sender_identity(&self) -> &SenderIdentity {
        &self.sender_identity
    }
    pub fn transfer_id(&self) -> &TransferId {
        &self.transfer_id
    }
}

/// The only sender-controlled envelope. Receiver generation and sender identity
/// come from local receiver state and authenticated peer credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferRequest {
    protocol_version: u16,
    transfer_id: TransferId,
    digest_version: DigestVersion,
    payload: SemanticPayload,
}

/// Type-state boundary for callers that will hand a request to storage.
/// Its fields are private and it can only be created by full validation.
/// ```compile_fail
/// use vemi_contract::nearby::ValidatedTransferRequest;
/// let _request = ValidatedTransferRequest {};
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedTransferRequest {
    transfer_id: TransferId,
    digest_version: DigestVersion,
    payload: SemanticPayload,
}

impl ValidatedTransferRequest {
    pub fn transfer_id(&self) -> &TransferId {
        &self.transfer_id
    }

    pub fn digest_version(&self) -> DigestVersion {
        self.digest_version
    }

    pub fn payload(&self) -> &SemanticPayload {
        &self.payload
    }

    pub fn payload_digest(&self) -> Result<PayloadDigest, TransferError> {
        self.payload.digest(self.digest_version)
    }

    pub fn transfer_key(
        &self,
        receiver_generation: ReceiverGeneration,
        authenticated_sender: SenderIdentity,
    ) -> TransferKey {
        TransferKey::new(
            receiver_generation,
            authenticated_sender,
            self.transfer_id.clone(),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SemanticPayload {
    Text {
        text: String,
        #[serde(deserialize_with = "required_option")]
        title: Option<String>,
    },
    Url {
        url: String,
        #[serde(deserialize_with = "required_option")]
        text: Option<String>,
        #[serde(deserialize_with = "required_option")]
        title: Option<String>,
    },
}

fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DigestVersion(u16);

impl DigestVersion {
    pub const V1: Self = Self(DIGEST_VERSION_1);

    pub const fn from_raw(value: u16) -> Self {
        Self(value)
    }
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

impl Serialize for DigestVersion {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u16(self.0)
    }
}

impl<'de> Deserialize<'de> for DigestVersion {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        u16::deserialize(deserializer).map(Self)
    }
}

/// Lowercase 64-character SHA-256 hex, intentionally JSON-friendly for Kotlin.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PayloadDigest(String);

impl PayloadDigest {
    fn from_bytes(bytes: [u8; 32]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut output = String::with_capacity(64);
        for byte in bytes {
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 0x0f) as usize] as char);
        }
        Self(output)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for PayloadDigest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PayloadDigest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        if is_sha256_hex(&value) {
            Ok(Self(value))
        } else {
            Err(de::Error::custom("Неверный SHA-256 digest"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    PendingAcceptance,
    Saved,
    Deleted,
    RecoveryRequired,
}

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum TransferError {
    #[error("Некорректный Nearby transfer: {0}")]
    InvalidRequest(String),
    #[error("Версия Nearby protocol не поддерживается")]
    UnsupportedProtocolVersion,
    #[error("Версия semantic digest не поддерживается")]
    UnsupportedDigestVersion,
    #[error("Payload превышает допустимый размер")]
    PayloadTooLarge,
    #[error("Transfer ID уже связан с другим semantic payload")]
    TransferIdConflict,
    #[error("Требуется восстановление Nearby transfer journal")]
    RecoveryRequired,
    #[error("Отправитель не авторизован")]
    SenderNotAuthorized,
}

impl TransferRequest {
    pub fn parse_json(bytes: &[u8]) -> Result<ValidatedTransferRequest, TransferError> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(TransferError::PayloadTooLarge);
        }
        let request: Self = serde_json::from_slice(bytes)
            .map_err(|error| TransferError::InvalidRequest(error.to_string()))?;
        request.validate()
    }

    fn validate(self) -> Result<ValidatedTransferRequest, TransferError> {
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(TransferError::UnsupportedProtocolVersion);
        }
        if self.digest_version != DigestVersion::V1 {
            return Err(TransferError::UnsupportedDigestVersion);
        }
        self.payload.validate()?;
        Ok(ValidatedTransferRequest {
            transfer_id: self.transfer_id,
            digest_version: self.digest_version,
            payload: self.payload,
        })
    }
}

impl SemanticPayload {
    pub fn validate(&self) -> Result<(), TransferError> {
        match self {
            Self::Text { text, title } => {
                validate_text(text, MAX_TEXT_BYTES)?;
                validate_title(title.as_deref())
            }
            Self::Url { url, text, title } => {
                if url.len() > MAX_URL_BYTES {
                    return Err(TransferError::PayloadTooLarge);
                }
                if !vemi_core::model::valid_url(url) {
                    return Err(TransferError::InvalidRequest("Неверный URL".into()));
                }
                if let Some(text) = text {
                    validate_text(text, MAX_TEXT_BYTES)?;
                }
                validate_title(title.as_deref())
            }
        }
    }

    /// V1 bytes: domain + u16 BE version + kind byte + optional title + content.
    /// Strings are exact UTF-8 (no Unicode, URL, or whitespace normalization).
    pub fn encode(&self, version: DigestVersion) -> Result<Vec<u8>, TransferError> {
        if version != DigestVersion::V1 {
            return Err(TransferError::UnsupportedDigestVersion);
        }
        self.validate()?;
        let mut output = Vec::with_capacity(64);
        output.extend_from_slice(DIGEST_DOMAIN);
        output.extend_from_slice(&version.as_u16().to_be_bytes());
        match self {
            Self::Text { text, title } => {
                output.push(1);
                encode_optional_string(&mut output, title.as_deref())?;
                encode_string(&mut output, text)?;
            }
            Self::Url { url, text, title } => {
                output.push(2);
                encode_optional_string(&mut output, title.as_deref())?;
                encode_string(&mut output, url)?;
                encode_optional_string(&mut output, text.as_deref())?;
            }
        }
        Ok(output)
    }

    pub fn digest(&self, version: DigestVersion) -> Result<PayloadDigest, TransferError> {
        let encoded = self.encode(version)?;
        Ok(PayloadDigest::from_bytes(Sha256::digest(encoded).into()))
    }
}

/// A durable binding compared on retry. Material ID intentionally is not part
/// of the sender request or semantic digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferBinding {
    pub key: TransferKey,
    pub digest_version: DigestVersion,
    pub digest: PayloadDigest,
}

impl TransferBinding {
    pub fn verify_retry(
        &self,
        key: &TransferKey,
        digest: &PayloadDigest,
        version: DigestVersion,
    ) -> Result<(), TransferError> {
        if self.key != *key {
            return Err(TransferError::InvalidRequest(
                "Transfer key не совпадает".into(),
            ));
        }
        if self.digest_version != version {
            return Err(TransferError::UnsupportedDigestVersion);
        }
        if self.digest != *digest {
            return Err(TransferError::TransferIdConflict);
        }
        Ok(())
    }
}

fn validate_text(value: &str, limit: usize) -> Result<(), TransferError> {
    if value.is_empty() || value.len() > limit || value.contains('\0') {
        return Err(if value.len() > limit {
            TransferError::PayloadTooLarge
        } else {
            TransferError::InvalidRequest("Пустой текст или NUL в payload".into())
        });
    }
    Ok(())
}

fn validate_title(value: Option<&str>) -> Result<(), TransferError> {
    if let Some(value) = value {
        if value.chars().count() > MAX_TITLE_CHARS {
            return Err(TransferError::InvalidRequest(
                "title превышает 200 Unicode scalar values".into(),
            ));
        }
        if value.len() > MAX_TITLE_BYTES {
            return Err(TransferError::PayloadTooLarge);
        }
        if value.trim().is_empty()
            || value
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            return Err(TransferError::InvalidRequest(
                "title должен быть непустым и однострочным без control characters".into(),
            ));
        }
    }
    Ok(())
}

fn encode_optional_string(output: &mut Vec<u8>, value: Option<&str>) -> Result<(), TransferError> {
    match value {
        None => output.push(0),
        Some(value) => {
            output.push(1);
            encode_string(output, value)?;
        }
    }
    Ok(())
}

fn encode_string(output: &mut Vec<u8>, value: &str) -> Result<(), TransferError> {
    let length = u32::try_from(value.len()).map_err(|_| TransferError::PayloadTooLarge)?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(value.as_bytes());
    Ok(())
}

impl fmt::Display for PayloadDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
