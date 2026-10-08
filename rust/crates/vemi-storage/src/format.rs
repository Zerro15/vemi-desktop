use crate::vault::{atomic_write, managed};
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};
use vemi_core::error::{DomainError, Result};
use vemi_core::model::{Material, TaskStatus};

pub(crate) fn needs_task_state_v2(material: &Material) -> bool {
    material
        .actions
        .iter()
        .chain(&material.analysis.suggested_actions)
        .any(|action| action.status == TaskStatus::Done)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VaultFormat {
    pub format_version: u32,
    pub material_format_version: u32,
}
pub(crate) fn check(root: &Path) -> Result<Option<VaultFormat>> {
    let path = managed(root, "vault.json")?;
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(DomainError::Storage),
    };
    let mut bytes = vec![];
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| DomainError::Storage)?;
    if bytes.len() > 4096 {
        return Err(DomainError::Corrupt);
    }
    let version: VaultFormat = serde_json::from_slice(&bytes).map_err(|_| DomainError::Corrupt)?;
    if version.format_version != 1 || !(1..=2).contains(&version.material_format_version) {
        return Err(DomainError::Invalid(
            "Неизвестная версия Vault. Откройте совместимой версией Vemi; repair запрещён.".into(),
        ));
    }
    Ok(Some(version))
}
pub(crate) fn mark_task_state_v2(root: &Path) -> Result<()> {
    let path = managed(root, "vault.json")?;
    let mut version = check(root)?.ok_or_else(|| {
        DomainError::Invalid("Для Task status нужен migrate-format с резервной копией".into())
    })?;
    if version.material_format_version < 2 {
        version.material_format_version = 2;
        let bytes = serde_json::to_vec_pretty(&version).map_err(|_| DomainError::Corrupt)?;
        atomic_write(&path, &bytes)?;
    }
    Ok(())
}
pub(crate) fn initialize(root: &Path) -> Result<()> {
    if check(root)?.is_none() {
        atomic_write(
            &managed(root, "vault.json")?,
            b"{\"formatVersion\":1,\"materialFormatVersion\":1}\n",
        )?;
    }
    Ok(())
}
