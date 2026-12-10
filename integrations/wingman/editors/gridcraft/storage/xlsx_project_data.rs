//! Opaque native-project extensions carried in a custom XML part, not worksheet cells.
use crate::{IoError, xml};
use gridcraft_model::{
    Workbook,
    preserved::{Preserved, PreservedPart, PreservedRel},
};
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTENT_TYPE: &str = "application/vnd.craft.project-data+xml";
const PART: &str = "customXml/craft-project-data.xml";
const LIMIT: usize = 32 * 1024 * 1024;

pub(crate) fn read(wb: &mut Workbook, cx: &mut crate::read::Ctx<'_>) {
    let result = (|| {
        let Some(types) = cx.pkg.read_limited("[Content_Types].xml", LIMIT as u64)? else { return Ok(()) };
        let types = xml::parse(&types)?;
        let overrides: BTreeMap<_, _> = types
            .kids("Override")
            .filter_map(|e| Some((crate::package::normalize(&crate::package::resolve("", e.attr("PartName")?)), e.attr("ContentType")?)))
            .collect();
        let defaults: BTreeMap<_, _> =
            types.kids("Default").filter_map(|e| Some((e.attr("Extension")?.to_ascii_lowercase(), e.attr("ContentType")?))).collect();
        let mut names: std::collections::BTreeSet<_> =
            overrides.iter().filter(|(_, kind)| **kind == CONTENT_TYPE).map(|(name, _)| name.clone()).collect();
        names.extend(cx.pkg.names().into_iter().filter(|name| {
            let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
            overrides.get(name).copied().or_else(|| extension.as_ref().and_then(|ext| defaults.get(ext).copied())) == Some(CONTENT_TYPE)
        }));
        let names: Vec<_> = names.into_iter().collect();
        let [name] = names.as_slice() else {
            return if names.is_empty() { Ok(()) } else { Err(IoError::Format("duplicate project extension parts".into())) };
        };
        let Some(bytes) = cx.pkg.read_limited(name, LIMIT as u64)? else {
            return Err(IoError::Format("missing project extension part".into()));
        };
        let bytes: Arc<[u8]> = bytes.into();
        // Keep invalid optional data opaque, independently of the generic passthrough part budget.
        let kept = Arc::make_mut(wb.preserved.get_or_insert_with(|| Arc::new(Preserved::default())));
        if !kept.parts.iter().any(|p| crate::package::normalize(&p.name) == *name) {
            kept.parts.push(PreservedPart { name: name.clone(), content_type: CONTENT_TYPE.into(), data: bytes.clone(), ..Default::default() });
            kept.rels.push(relation(kept, name));
        }
        let root = xml::parse(&bytes)?;
        if root.name != "projectData" {
            return Err(IoError::Format("invalid project extension root".into()));
        }
        wb.extensions = serde_json::from_str::<BTreeMap<String, Arc<serde_json::Value>>>(&root.text)
            .map_err(|e| IoError::Format(format!("project extensions JSON at line {}, column {}", e.line(), e.column())))?;
        kept.parts.retain(|p| crate::package::normalize(&p.name) != *name);
        kept.rels.retain(|r| crate::package::normalize(&r.target) != *name);
        kept.package_rels.retain(|r| crate::package::normalize(&r.target) != *name);
        Ok(())
    })();
    if let Err(error) = result {
        cx.warn(format!("Optional project extensions could not be read and were left opaque: {error}"));
    }
}

pub(crate) fn prepare(wb: &Workbook) -> Result<Option<Workbook>, IoError> {
    let old = wb.preserved.as_ref().is_some_and(|p| p.parts.iter().any(|p| p.content_type == CONTENT_TYPE));
    if wb.extensions.is_empty() {
        return Ok(None);
    }
    if old {
        return Err(IoError::Format("opaque project extension data is already in use; it has been left unchanged".into()));
    }
    let mut copy = wb.clone();
    let data = copy.preserved.get_or_insert_with(|| Arc::new(Preserved::default()));
    let data = Arc::make_mut(data);
    let removed: Vec<_> = data.parts.iter().filter(|p| p.content_type == CONTENT_TYPE).map(|p| p.name.clone()).collect();
    data.parts.retain(|p| p.content_type != CONTENT_TYPE);
    data.rels.retain(|r| !removed.contains(&r.target));
    data.package_rels.retain(|r| !removed.contains(&r.target));
    if !copy.extensions.is_empty() {
        let json = serde_json::to_string(&copy.extensions)
            .map_err(|e| IoError::Format(e.to_string()))?
            .replace('\u{fffe}', "\\ufffe")
            .replace('\u{ffff}', "\\uffff");
        craft_ai_agents::wingman::project_data::check_json(json.as_bytes()).map_err(IoError::Format)?;
        let text = format!("<projectData xmlns=\"urn:craft:project-data:1\">{}</projectData>", xml::esc(&json));
        if text.len() > LIMIT {
            return Err(IoError::TooLarge("project extensions".into()));
        }
        if data.parts.iter().any(|p| p.name.eq_ignore_ascii_case(PART)) {
            return Err(IoError::Format("project extension part name is already in use".into()));
        }
        data.parts.push(PreservedPart {
            name: PART.into(),
            content_type: CONTENT_TYPE.into(),
            data: Arc::from(text.into_bytes()),
            ..Default::default()
        });
        data.rels.push(relation(data, PART));
    }
    Ok(Some(copy))
}

fn relation(data: &Preserved, target: &str) -> PreservedRel {
    let mut sequence = data.rels.len();
    let id = loop {
        let id = format!("craftProjectData{sequence}");
        if !data.rels.iter().any(|r| r.id == id) {
            break id;
        }
        sequence += 1;
    };
    PreservedRel {
        id,
        rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml".into(),
        target: target.into(),
        external: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_content_types_load_project_data_but_an_override_takes_precedence() {
        let mut wb = Workbook::new();
        let data = Arc::new(serde_json::json!({"draft":"retained"}));
        wb.extensions.insert("fixture".into(), data.clone());
        let bytes = crate::write_xlsx(&wb).unwrap();
        for overridden in [false, true] {
            let mut pkg = crate::package::Package::open(&bytes).unwrap();
            let mut parts = Vec::new();
            for name in pkg.names() {
                let mut content = pkg.read(&name).unwrap().unwrap();
                if name.eq_ignore_ascii_case("[Content_Types].xml") {
                    let mut types = String::from_utf8(content).unwrap();
                    let at = types.find(&format!("PartName=\"/{PART}\"")).unwrap();
                    let start = types[..at].rfind('<').unwrap();
                    let end = at + types[at..].find("/>").unwrap() + 2;
                    types.replace_range(start..end, "");
                    let default = format!("<Default Extension=\"craftdata\" ContentType=\"{CONTENT_TYPE}\"/>");
                    let extra = if overridden {
                        "<Override PartName=\"/customXml/project.craftdata\" ContentType=\"application/octet-stream\"/>"
                    } else {
                        ""
                    };
                    content = types.replace("</Types>", &format!("{default}{extra}</Types>")).into_bytes();
                }
                parts.push((if name.eq_ignore_ascii_case(PART) { "customXml/project.craftdata".into() } else { name }, content));
            }
            let refs: Vec<_> = parts.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
            let (back, report) = crate::read_xlsx(&crate::tests::make_zip(&refs)).unwrap();
            if overridden {
                assert!(back.extensions.is_empty());
            } else {
                assert_eq!(back.extensions.get("fixture"), Some(&data));
                assert!(!report.warnings.iter().any(|warning| warning.contains("project extensions")));
            }
        }
    }

    #[test]
    fn malformed_optional_data_remains_opaque_and_cannot_be_overwritten() {
        let mut wb = Workbook::new();
        let mut kept = Preserved::default();
        kept.parts.push(PreservedPart {
            name: PART.into(),
            content_type: CONTENT_TYPE.into(),
            data: Arc::from(b"not XML".as_slice()),
            ..Default::default()
        });
        kept.rels.push(relation(&kept, PART));
        wb.preserved = Some(Arc::new(kept));
        let encoded = crate::write_xlsx(&wb).unwrap();
        let (mut back, _) = crate::read_xlsx(&encoded).unwrap();
        assert!(back.extensions.is_empty());
        assert!(back.preserved.as_ref().unwrap().parts.iter().any(|p| p.name == PART && &*p.data == b"not XML"));
        back.extensions.insert("fixture".into(), Arc::new(serde_json::json!({"draft":"new"})));
        assert!(prepare(&back).is_err());
    }

    #[test]
    fn project_metadata_round_trips_and_can_be_deleted_without_touching_cells() {
        let mut wb = Workbook::new();
        let data = Arc::new(serde_json::json!({"version":1,"draft":"<draft> & Unicode λ\u{fffe}\u{ffff}"}));
        wb.extensions.insert("test.conversations".into(), data.clone());
        let encoded = crate::write_xlsx(&wb).unwrap();
        let (mut back, _) = crate::read_xlsx(&encoded).unwrap();
        assert_eq!(back.extensions.get("test.conversations"), Some(&data));
        assert_eq!(back.active().unwrap().cells.len(), wb.active().unwrap().cells.len());
        back.extensions.clear();
        let (removed, _) = crate::read_xlsx(&crate::write_xlsx(&back).unwrap()).unwrap();
        assert!(removed.extensions.is_empty());
        assert!(!removed.preserved.as_ref().is_some_and(|p| p.parts.iter().any(|p| p.content_type == CONTENT_TYPE)));
    }
}
