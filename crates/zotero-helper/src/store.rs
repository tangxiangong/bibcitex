//! In-memory Zotero library, collection, and item store with snapshot and delta sync.

use crate::protocol::{CollectionRecord, ItemRecord, LibraryRecord, SearchScope};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct ZoteroStore {
    pub libraries: HashMap<i64, LibraryRecord>,
    pub current_library_id: Option<i64>,
    pub collections: HashMap<i64, CollectionRecord>,
    pub items: HashMap<i64, ItemRecord>,
}

impl ZoteroStore {
    pub fn apply_snapshot(
        &mut self,
        libraries: Vec<LibraryRecord>,
        current_library_id: Option<i64>,
        collections: Vec<CollectionRecord>,
        items: Vec<ItemRecord>,
    ) {
        self.libraries = libraries.into_iter().map(|lib| (lib.id, lib)).collect();
        self.current_library_id = current_library_id;
        self.collections = collections.into_iter().map(|col| (col.id, col)).collect();
        self.items = items.into_iter().map(|item| (item.id, item)).collect();
    }

    pub fn apply_delta(
        &mut self,
        upsert_libraries: Vec<LibraryRecord>,
        remove_library_ids: Vec<i64>,
        upsert_collections: Vec<CollectionRecord>,
        remove_collection_ids: Vec<i64>,
        upsert_items: Vec<ItemRecord>,
        remove_item_ids: Vec<i64>,
    ) {
        for id in remove_library_ids {
            self.libraries.remove(&id);
        }
        for lib in upsert_libraries {
            self.libraries.insert(lib.id, lib);
        }

        for id in remove_collection_ids {
            self.collections.remove(&id);
        }
        for col in upsert_collections {
            self.collections.insert(col.id, col);
        }

        for id in remove_item_ids {
            self.items.remove(&id);
        }
        for item in upsert_items {
            self.items.insert(item.id, item);
        }
    }

    pub fn set_current_library(&mut self, library_id: Option<i64>) {
        self.current_library_id = library_id;
    }

    pub fn sorted_libraries(&self) -> Vec<LibraryRecord> {
        let mut libs: Vec<_> = self.libraries.values().cloned().collect();
        libs.sort_by(|a, b| {
            b.is_user_library
                .cmp(&a.is_user_library)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.id.cmp(&b.id))
        });
        libs
    }

    pub fn library_name(&self, library_id: i64) -> String {
        self.libraries
            .get(&library_id)
            .map(|lib| lib.name.clone())
            .unwrap_or_default()
    }

    pub fn resolve_scope_library_id(&self, scope: &SearchScope) -> Option<i64> {
        match scope {
            SearchScope::All => None,
            SearchScope::Current => self.current_library_id,
            SearchScope::Library { library_id } => Some(*library_id),
        }
    }

    pub fn collection_path(&self, collection_id: i64) -> String {
        let mut parts = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = Some(collection_id);
        while let Some(id) = cursor {
            if !seen.insert(id) {
                break;
            }
            let Some(col) = self.collections.get(&id) else {
                break;
            };
            parts.push(col.name.as_str());
            cursor = col.parent_id;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// Returns `collection_id` plus all descendant collection IDs (for recursive collection filtering).
    pub fn collection_subtree(&self, root_id: i64) -> HashSet<i64> {
        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        for col in self.collections.values() {
            if let Some(parent_id) = col.parent_id {
                children.entry(parent_id).or_default().push(col.id);
            }
        }
        let mut result = HashSet::new();
        let mut stack = vec![root_id];
        while let Some(id) = stack.pop() {
            if result.insert(id)
                && let Some(kids) = children.get(&id)
            {
                stack.extend(kids.iter().copied());
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_delta_and_collection_hierarchy_work() {
        let mut store = ZoteroStore::default();
        store.apply_snapshot(
            vec![
                LibraryRecord {
                    id: 1,
                    name: "My Library".into(),
                    is_user_library: true,
                },
                LibraryRecord {
                    id: 2,
                    name: "Group A".into(),
                    is_user_library: false,
                },
            ],
            Some(1),
            vec![
                CollectionRecord {
                    id: 10,
                    library_id: 1,
                    parent_id: None,
                    name: "ML".into(),
                },
                CollectionRecord {
                    id: 11,
                    library_id: 1,
                    parent_id: Some(10),
                    name: "Transformers".into(),
                },
            ],
            vec![ItemRecord {
                id: 100,
                library_id: 1,
                citation_key: "vaswani2017".into(),
                title: "Attention Is All You Need".into(),
                authors: vec!["Vaswani, Ashish".into()],
                year: "2017".into(),
                item_type: "conferencePaper".into(),
                collection_ids: vec![11],
                tags: vec!["nlp".into()],
            }],
        );

        assert_eq!(store.collection_path(11), "ML / Transformers");
        let subtree = store.collection_subtree(10);
        assert!(subtree.contains(&10));
        assert!(subtree.contains(&11));

        store.apply_delta(
            vec![],
            vec![],
            vec![],
            vec![],
            vec![ItemRecord {
                id: 101,
                library_id: 2,
                citation_key: "lecun2015".into(),
                title: "Deep learning".into(),
                authors: vec!["LeCun, Yann".into()],
                year: "2015".into(),
                item_type: "journalArticle".into(),
                collection_ids: vec![],
                tags: vec!["dl".into()],
            }],
            vec![100],
        );

        assert!(!store.items.contains_key(&100));
        assert!(store.items.contains_key(&101));
    }
}
