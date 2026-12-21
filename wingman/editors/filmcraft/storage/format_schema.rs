//! Native extensions must not be silently discarded by earlier project readers.
use super::{FORMAT_ID, FormatError, Migration, Project, ProjectView};
use craft_fcproj_format::records::ProjectRecords;
use craft_fcproj_format::{EnvelopeIn, EnvelopeOut};

// Private to the legacy embedded format. The editor's public schema and migration
// history must still describe ordinary projects, including those with a sidecar.
const SCHEMA_VERSION: u32 = craft_fcproj_format::SCHEMA_VERSION + 1;
const MIGRATIONS: &[Migration] = &migrations();

pub(super) fn version_for(project: &Project) -> u32 {
    if project.extensions.is_empty() { craft_fcproj_format::SCHEMA_VERSION } else { SCHEMA_VERSION }
}

fn check_extensions(document: &serde_json::Value, found: u32) -> Result<(), FormatError> {
    if found == SCHEMA_VERSION && document["project"]["extensions"].as_object().is_none_or(serde_json::Map::is_empty) {
        return Err(FormatError::TooNew { found, supported: craft_fcproj_format::SCHEMA_VERSION });
    }
    Ok(())
}

/// Reuse the shared record codec's structural checks after the native migrations.
/// Its temporary schema tag never escapes the boundary: v23 adds only opaque data.
pub fn split_records(bytes: &[u8]) -> Result<ProjectRecords, FormatError> {
    let document: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| FormatError::Corrupt(error.to_string()))?;
    let version = super::detect_version(&document)?;
    if version <= craft_fcproj_format::SCHEMA_VERSION {
        return ProjectRecords::split(bytes);
    }
    check_extensions(&document, version)?;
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
        check_extensions(&records.envelope, found)?;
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
    let schema_version = version_for(project);
    let envelope = EnvelopeOut { format: FORMAT_ID, schema_version, generator, project, view };
    let result = if pretty { serde_json::to_vec_pretty(&envelope) } else { serde_json::to_vec(&envelope) };
    result.unwrap_or_default()
}

pub(super) fn decode(bytes: &[u8]) -> Result<(EnvelopeIn<Project>, u32), FormatError> {
    // Keep the stock decoder (including its identity check) on the ordinary fast path.
    // A newer version number alone does not identify an embedded-extension file.
    match craft_fcproj_format::decode(bytes) {
        Err(error @ FormatError::TooNew { found: SCHEMA_VERSION, .. }) => {
            let env: EnvelopeIn<Project> = serde_json::from_slice(bytes).map_err(|error| FormatError::Corrupt(error.to_string()))?;
            if env.project.extensions.is_empty() {
                return Err(error);
            }
            Ok((env, SCHEMA_VERSION))
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidecar_only_projects_keep_the_stock_schema_through_record_conversion() {
        let project = Project::default();
        let bytes = encode(&project, None, "fixture".into(), false);
        assert!(craft_fcproj_format::decode::<Project>(&bytes).is_ok());
        assert!(!crate::decode(&bytes).unwrap().migrated());
        let document = join_records(split_records(&bytes).unwrap()).unwrap();
        assert_eq!(document["schema_version"], craft_fcproj_format::SCHEMA_VERSION);
        assert!(craft_fcproj_format::decode::<Project>(&serde_json::to_vec(&document).unwrap()).is_ok());
    }

    #[test]
    fn a_newer_version_without_extensions_is_not_a_legacy_wingman_project() {
        let bytes = encode(&Project::default(), None, "fixture".into(), false);
        let mut records = split_records(&bytes).unwrap();
        records.envelope["schema_version"] = SCHEMA_VERSION.into();
        assert!(matches!(join_records(records), Err(FormatError::TooNew { .. })));
        let mut document: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        document["schema_version"] = SCHEMA_VERSION.into();
        let future = serde_json::to_vec(&document).unwrap();
        assert!(matches!(decode(&future), Err(FormatError::TooNew { .. })));
        assert!(matches!(split_records(&future), Err(FormatError::TooNew { .. })));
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

        // Saving after the last legacy extension migrates must put the folder back on the
        // stock schema too, so an ordinary reader can reopen the unpacked project.
        let (mut snapshot, loaded) = crate::project_folder::FolderSnapshot::open(&folder.join(crate::project_folder::ROOT)).unwrap();
        let view = loaded.view.unwrap_or_default();
        let mut migrated = loaded.project.clone();
        migrated.extensions.clear();
        snapshot.save(&loaded.project, &view, &migrated, &view).unwrap();
        let clean = root.path().join("clean.fcproj");
        crate::project_folder::unpack(&folder, &clean).unwrap();
        let (env, _) = craft_fcproj_format::decode::<Project>(&std::fs::read(clean).unwrap()).unwrap();
        assert_eq!(env.project, migrated);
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
