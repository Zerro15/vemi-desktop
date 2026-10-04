//! Deterministic real-filesystem vault generator for profiling. Never operates on an existing path.
use crate::vault::document;
use chrono::{TimeZone, Utc};
use sha2::Digest;
use std::{fs, path::Path};
use vemi_core::{
    error::{DomainError, Result},
    id::Id,
    model::{Analysis, Material, MaterialKind, Memory, Metadata},
};

pub fn generate_fixture(root: &Path, count: u32, seed: u64) -> Result<Vec<Id>> {
    if count == 0 || count > 100_000 {
        return Err(DomainError::Invalid("Count должен быть 1..100000".into()));
    }
    fs::create_dir(root)
        .map_err(|_| DomainError::Invalid("Fixture destination должна быть новой папкой".into()))?;
    crate::format::initialize(root)?;
    fs::create_dir(root.join("materials")).map_err(|_| DomainError::Storage)?;
    fs::create_dir(root.join("originals")).map_err(|_| DomainError::Storage)?;
    let mut ids = Vec::with_capacity(count as usize);
    let timestamp = 1_760_000_000_000u64;
    let created = Utc
        .timestamp_millis_opt(timestamp as i64)
        .single()
        .ok_or(DomainError::Corrupt)?;
    for index in 0..count {
        let mut bytes = [0u8; 16];
        let millis = timestamp + u64::from(index);
        bytes[0..6].copy_from_slice(&millis.to_be_bytes()[2..8]);
        let entropy = crate::recovery::hash_file_bytes(seed, index);
        bytes[6] = 0x70 | entropy[0] & 0x0f;
        bytes[7] = entropy[1];
        bytes[8] = 0x80 | entropy[2] & 0x3f;
        bytes[9..16].copy_from_slice(&entropy[3..10]);
        let id = Id::from_uuid(uuid::Uuid::from_bytes(bytes));
        ids.push(id);
        let (kind, extension) = match index % 100 {
            0 => (MaterialKind::Pdf, Some("pdf")),
            1 => (MaterialKind::Image, Some("png")),
            2 => (MaterialKind::File, Some("bin")),
            3 => (MaterialKind::Url, None),
            _ => (MaterialKind::Text, None),
        };
        let metadata = Metadata {
            title: format!("Fixture {index}"),
            category: format!("Category {}", index % 7),
            project: format!("Project {}", index % 13),
            tags: vec![format!("seed-{seed}"), format!("group-{}", index % 19)],
        };
        let mut m = Material::new(kind, metadata.clone(), created);
        m.id = id;
        m.body = format!("seed-{seed} fixture-{index} ").repeat(match index % 4 {
            0 => 8,
            1 => 32,
            2 => 128,
            _ => 16,
        });
        if kind == MaterialKind::Url {
            m.url = Some(format!("https://fixture.invalid/material/{index}"));
        }
        if let Some(ext) = extension {
            let dir = root.join("originals").join(id.to_string());
            fs::create_dir(&dir).map_err(|_| DomainError::Storage)?;
            let content = match ext {
                "pdf" => format!("%PDF-1.7\nfixture seed={seed} item={index}\n").into_bytes(),
                "png" => [
                    b"\x89PNG\r\n\x1a\n".as_slice(),
                    format!("fixture seed={seed} item={index}\n").as_bytes(),
                ]
                .concat(),
                _ => format!("fixture-original seed={seed} item={index}\n").into_bytes(),
            };
            let original = dir.join(format!("source.{ext}"));
            fs::write(&original, &content).map_err(|_| DomainError::Storage)?;
            m.original_ref = Some(format!("originals/{id}/source.{ext}"));
            m.original_name = Some(format!("fixture.{ext}"));
            let hash = format!("{:x}", sha2::Sha256::digest(&content));
            fs::write(dir.join("original.sha256"), hash).map_err(|_| DomainError::Storage)?;
        }
        if index % 10 == 0 {
            m.confirmed = Some(Memory {
                text: format!("confirmed memory fixture {index}"),
                metadata: metadata.clone(),
                confirmed_at: created,
            });
        }
        if index % 100 == 0 {
            m.deleted_at = Some(created);
        }
        m.analysis = Analysis::default();
        m.validate()?;
        let dir = root.join("materials").join(id.to_string());
        fs::create_dir(&dir).map_err(|_| DomainError::Storage)?;
        fs::write(dir.join("source.md"), document(&m)?).map_err(|_| DomainError::Storage)?;
    }
    Ok(ids)
}
