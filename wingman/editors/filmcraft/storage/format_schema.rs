//! Native extensions must not be silently discarded by earlier project readers.
use super::{FORMAT_ID, FormatError, Migration, Project, ProjectView};
use craft_fcproj_format::records::ProjectRecords;
use craft_fcproj_format::{EnvelopeIn, EnvelopeOut};

pub const SCHEMA_VERSION: u32 = craft_fcproj_format::SCHEMA_VERSION + 1;
pub const MIGRATIONS: &[Migration] = &migrations();

/// Reuse the shared record codec's structural checks after the native migrations.
/// Its temporary schema tag never escapes the boundary: v23 adds only opaque data.
pub fn split_records(bytes: &[u8]) -> Result<ProjectRecords, FormatError> {
    let document: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| FormatError::Corrupt(error.to_string()))?;
    let version = super::detect_version(&document)?;
    if version <= craft_fcproj_format::SCHEMA_VERSION {
        return ProjectRecords::split(bytes);
    }
    let mut document = super::migrate_with(MIGRATIONS, document, version)?;
    document["schema_version"] = craft_fcproj_format::SCHEMA_VERSION.into();
    let bytes = serde_json::to_vec(&document).map_err(|error| FormatError::Corrupt(error.to_string()))?;
    let mut records = ProjectRecords::split(&bytes)?;
    records.envelope["schema_version"] = SCHEMA_VERSION.into();
    Ok(records)
}

pub fn join_records(mut records: ProjectRecords) -> Result<serde_json::Value, FormatError> {
    let found = super::detect_version(&records.envelope)?;
    if found > SCHEMA_VERSION {
        return Err(FormatError::TooNew { found, supported: SCHEMA_VERSION });
    }
    if found == SCHEMA_VERSION {
        records.envelope["schema_version"] = craft_fcproj_format::SCHEMA_VERSION.into();
    }
    let mut document = records.into_document()?;
    document["schema_version"] = found.into();
    Ok(document)
}

const fn migrations() -> [Migration; craft_fcproj_format::SCHEMA_VERSION as usize] {
    let mut steps: [Migration; craft_fcproj_format::SCHEMA_VERSION as usize] = [|value| Ok(value); craft_fcproj_format::SCHEMA_VERSION as usize];
    let mut i = 0;
    while i < craft_fcproj_format::MIGRATIONS.len() {
        steps[i] = craft_fcproj_format::MIGRATIONS[i];
        i += 1;
    }
    steps
}

pub(super) fn encode(project: &Project, view: Option<&ProjectView>, generator: String, pretty: bool) -> Vec<u8> {
    let schema_version = if project.extensions.is_empty() { craft_fcproj_format::SCHEMA_VERSION } else { SCHEMA_VERSION };
    let envelope = EnvelopeOut { format: FORMAT_ID, schema_version, generator, project, view };
    let result = if pretty { serde_json::to_vec_pretty(&envelope) } else { serde_json::to_vec(&envelope) };
    result.unwrap_or_default()
}

pub(super) fn decode(bytes: &[u8]) -> Result<(EnvelopeIn<Project>, u32), FormatError> {
    #[derive(serde::Deserialize)]
    struct Probe {
        schema_version: Option<u32>,
    }
    let probe: Probe = serde_json::from_slice(bytes).map_err(|error| FormatError::Corrupt(error.to_string()))?;
    if probe.schema_version == Some(SCHEMA_VERSION) {
        #[derive(serde::Deserialize)]
        struct Identity {
            format: Option<String>,
        }
        let identity: Identity = serde_json::from_slice(bytes).map_err(|error| FormatError::Corrupt(error.to_string()))?;
        if identity.format.as_deref().is_some_and(|format| format != FORMAT_ID) {
            return Err(FormatError::NotAProject("unexpected format identity".into()));
        }
        return serde_json::from_slice(bytes).map(|env| (env, SCHEMA_VERSION)).map_err(|error| FormatError::Corrupt(error.to_string()));
    }
    if let Some(found) = probe.schema_version
        && found > SCHEMA_VERSION
    {
        return Err(FormatError::TooNew { found, supported: SCHEMA_VERSION });
    }
    craft_fcproj_format::decode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidecar_only_projects_keep_the_stock_schema_through_record_conversion() {
        let project = Project::default();
        let bytes = encode(&project, None, "fixture".into(), false);
        assert!(craft_fcproj_format::decode::<Project>(&bytes).is_ok());
        let document = join_records(split_records(&bytes).unwrap()).unwrap();
        assert_eq!(document["schema_version"], craft_fcproj_format::SCHEMA_VERSION);
        assert!(craft_fcproj_format::decode::<Project>(&serde_json::to_vec(&document).unwrap()).is_ok());
    }
    #[test]
    fn native_record_boundaries_keep_extensions_and_refuse_future_schemas() {
        let mut project = Project::default();
        project.extensions.insert("fixture".into(), std::sync::Arc::new(serde_json::json!({"draft":"kept"})));
        let bytes = encode(&project, None, "fixture".into(), false);
        let mut original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        original["unrecognized"] = serde_json::json!({"retained":true});
        let bytes = serde_json::to_vec(&original).unwrap();
        let records = split_records(&bytes).unwrap();
        assert_eq!(join_records(records).unwrap(), original);
        let mut records = split_records(&bytes).unwrap();
        records.envelope["schema_version"] = (SCHEMA_VERSION + 1).into();
        assert!(matches!(join_records(records), Err(FormatError::TooNew { .. })));
        original["schema_version"] = (SCHEMA_VERSION + 1).into();
        assert!(matches!(split_records(&serde_json::to_vec(&original).unwrap()), Err(FormatError::TooNew { .. })));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn project_folder_conversion_keeps_legacy_extensions() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.fcproj");
        let folder = root.path().join("folder");
        let destination = root.path().join("copy.fcproj");
        let mut project = Project::default();
        project.extensions.insert("fixture".into(), std::sync::Arc::new(serde_json::json!({"draft":"Retained legacy data"})));
        std::fs::write(&source, encode(&project, None, "fixture".into(), false)).unwrap();
        crate::project_folder::pack(&source, &folder, crate::atomic_write_new).unwrap();
        crate::project_folder::unpack(&folder, &destination).unwrap();
        assert_eq!(decode(&std::fs::read(destination).unwrap()).unwrap().0.project.extensions, project.extensions);
    }

    #[test]
    fn native_extensions_require_a_reader_that_preserves_them() {
        let mut project = Project::default();
        project.extensions.insert("fixture".into(), std::sync::Arc::new(serde_json::json!({"draft":"Keep this chat"})));
        let bytes = encode(&project, None, "fixture".into(), false);
        assert!(matches!(craft_fcproj_format::decode::<Project>(&bytes), Err(FormatError::TooNew { .. })));
        assert_eq!(decode(&bytes).unwrap().0.project.extensions, project.extensions);
        assert_eq!(MIGRATIONS.len() as u32 + 1, SCHEMA_VERSION);
        let migrated = super::super::migrate_with(
            MIGRATIONS,
            serde_json::json!({"schema_version":craft_fcproj_format::SCHEMA_VERSION,"project":{}}),
            craft_fcproj_format::SCHEMA_VERSION,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], SCHEMA_VERSION);
    }
}
