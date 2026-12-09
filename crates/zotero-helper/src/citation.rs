//! Citation validation and formatting delegating to `bibcitex-service`.

use crate::protocol::{FormatOption, MissingKeyItem};
use crate::store::ZoteroStore;

pub fn format_options() -> Vec<FormatOption> {
    bibcitex_service::CITATION_FORMATS
        .iter()
        .map(|(id, label)| FormatOption {
            id: (*id).to_string(),
            label: (*label).to_string(),
        })
        .collect()
}

pub enum CitationBuild {
    Ready(String),
    MissingKeys(Vec<MissingKeyItem>),
}

/// Validates that all selected Zotero items have a non-empty Citation Key and formats them
/// using the exact same rules as the native BibCiTeX clients.
pub fn build_citation(
    store: &ZoteroStore,
    item_ids: &[i64],
    format: &str,
    mode: &str,
) -> CitationBuild {
    let mut keys = Vec::with_capacity(item_ids.len());
    let mut missing = Vec::new();

    for id in item_ids {
        let Some(item) = store.items.get(id) else {
            continue;
        };
        let key = item.citation_key.trim();
        if key.is_empty() {
            missing.push(MissingKeyItem {
                id: item.id,
                title: item.title.clone(),
                authors: item.authors.clone(),
                year: item.year.clone(),
            });
        } else {
            keys.push(key.to_string());
        }
    }

    if !missing.is_empty() {
        return CitationBuild::MissingKeys(missing);
    }

    CitationBuild::Ready(bibcitex_service::format_citation(&keys, format, mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ItemRecord, LibraryRecord};

    fn sample_store() -> ZoteroStore {
        let mut store = ZoteroStore::default();
        store.apply_snapshot(
            vec![LibraryRecord {
                id: 1,
                name: "My Library".into(),
                is_user_library: true,
            }],
            Some(1),
            vec![],
            vec![
                ItemRecord {
                    id: 1,
                    library_id: 1,
                    citation_key: "vaswani2017".into(),
                    title: "Attention Is All You Need".into(),
                    authors: vec!["Vaswani".into()],
                    year: "2017".into(),
                    item_type: "conferencePaper".into(),
                    collection_ids: vec![],
                    tags: vec![],
                },
                ItemRecord {
                    id: 2,
                    library_id: 1,
                    citation_key: "devlin2019".into(),
                    title: "BERT".into(),
                    authors: vec!["Devlin".into()],
                    year: "2019".into(),
                    item_type: "conferencePaper".into(),
                    collection_ids: vec![],
                    tags: vec![],
                },
                ItemRecord {
                    id: 3,
                    library_id: 1,
                    citation_key: "   ".into(),
                    title: "Missing Key Paper".into(),
                    authors: vec!["Alice".into()],
                    year: "2026".into(),
                    item_type: "journalArticle".into(),
                    collection_ids: vec![],
                    tags: vec![],
                },
            ],
        );
        store
    }

    #[test]
    fn formats_raw_latex_and_typst_matching_native_app() {
        let store = sample_store();
        match build_citation(&store, &[1, 2], "raw", "merged") {
            CitationBuild::Ready(text) => assert_eq!(text, "vaswani2017,devlin2019"),
            CitationBuild::MissingKeys(_) => panic!("unexpected missing keys"),
        }
        match build_citation(&store, &[1, 2], "cite", "merged") {
            CitationBuild::Ready(text) => assert_eq!(text, "\\cite{vaswani2017,devlin2019}"),
            CitationBuild::MissingKeys(_) => panic!("unexpected missing keys"),
        }
        match build_citation(&store, &[1, 2], "cite", "individual") {
            CitationBuild::Ready(text) => {
                assert_eq!(text, "\\cite{vaswani2017} \\cite{devlin2019}")
            }
            CitationBuild::MissingKeys(_) => panic!("unexpected missing keys"),
        }
        match build_citation(&store, &[1, 2], "typst", "merged") {
            CitationBuild::Ready(text) => assert_eq!(text, "@vaswani2017 @devlin2019"),
            CitationBuild::MissingKeys(_) => panic!("unexpected missing keys"),
        }
        match build_citation(&store, &[1, 2], "typst", "individual") {
            CitationBuild::Ready(text) => {
                assert_eq!(text, "@vaswani2017 #box[] @devlin2019")
            }
            CitationBuild::MissingKeys(_) => panic!("unexpected missing keys"),
        }
    }

    #[test]
    fn pauses_insertion_and_reports_missing_citation_keys() {
        let store = sample_store();
        match build_citation(&store, &[1, 3], "cite", "merged") {
            CitationBuild::MissingKeys(missing) => {
                assert_eq!(missing.len(), 1);
                assert_eq!(missing[0].id, 3);
                assert_eq!(missing[0].title, "Missing Key Paper");
            }
            CitationBuild::Ready(_) => panic!("expected missing keys"),
        }
    }
}
