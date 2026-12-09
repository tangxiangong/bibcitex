//! Field-aware search, collection/tag faceting, boolean AND, and `-` exclusion over Zotero items.

use crate::protocol::{
    CollectionFacet, ItemRecord, SearchHit, SearchResponse, SearchScope, TagFacet,
};
use crate::store::ZoteroStore;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClauseField {
    Any,
    Title,
    Author,
    Year,
    Key,
    Tag,
    Collection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QueryClause {
    negated: bool,
    field: ClauseField,
    value: String,
}

fn normalize(input: &str) -> String {
    input
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Tokenizes whitespace-separated clauses while preserving double-quoted values
/// (both `"phrase"` and `field:"phrase"` and `-field:"phrase"`).
fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn parse_query(raw: &str) -> Vec<QueryClause> {
    let mut clauses = Vec::new();
    for token in tokenize(raw) {
        let (negated, rest) = if let Some(stripped) = token.strip_prefix('-') {
            (true, stripped)
        } else {
            (false, token.as_str())
        };
        if rest.is_empty() {
            continue;
        }

        if let Some(tag_val) = rest.strip_prefix('#') {
            let value = normalize(tag_val);
            if !value.is_empty() {
                clauses.push(QueryClause {
                    negated,
                    field: ClauseField::Tag,
                    value,
                });
            }
            continue;
        }

        let (field, raw_value) = if let Some((prefix, val)) = rest.split_once(':') {
            let parsed_field = match prefix.to_ascii_lowercase().as_str() {
                "t" | "title" => Some(ClauseField::Title),
                "a" | "author" | "creator" => Some(ClauseField::Author),
                "y" | "year" | "date" => Some(ClauseField::Year),
                "k" | "key" | "citekey" | "citationkey" => Some(ClauseField::Key),
                "tag" | "tags" => Some(ClauseField::Tag),
                "c" | "col" | "collection" => Some(ClauseField::Collection),
                _ => None,
            };
            if let Some(field) = parsed_field {
                (field, val)
            } else {
                (ClauseField::Any, rest)
            }
        } else {
            (ClauseField::Any, rest)
        };

        let value = normalize(raw_value.trim());
        if value.is_empty() {
            continue;
        }
        clauses.push(QueryClause {
            negated,
            field,
            value,
        });
    }
    clauses
}

fn matches_year(item_year: &str, expr: &str) -> bool {
    let year_num = item_year
        .trim()
        .get(..4)
        .and_then(|s| s.parse::<i32>().ok());
    if let Some(y) = year_num {
        if let Some(rhs) = expr.strip_prefix(">=")
            && let Ok(bound) = rhs.parse::<i32>()
        {
            return y >= bound;
        }
        if let Some(rhs) = expr.strip_prefix("<=")
            && let Ok(bound) = rhs.parse::<i32>()
        {
            return y <= bound;
        }
        if let Some(rhs) = expr.strip_prefix('>')
            && let Ok(bound) = rhs.parse::<i32>()
        {
            return y > bound;
        }
        if let Some(rhs) = expr.strip_prefix('<')
            && let Ok(bound) = rhs.parse::<i32>()
        {
            return y < bound;
        }
        if let Some((start, end)) = expr.split_once('-')
            && let (Ok(a), Ok(b)) = (start.parse::<i32>(), end.parse::<i32>())
        {
            return y >= a && y <= b;
        }
    }
    item_year.contains(expr)
}

fn score_field(haystack: &str, needle: &str, base_weight: u64) -> Option<u64> {
    if haystack.is_empty() || needle.is_empty() {
        return None;
    }
    if haystack == needle {
        Some(base_weight * 4)
    } else if haystack.starts_with(needle) {
        Some(base_weight * 3)
    } else if haystack.contains(needle) {
        Some(base_weight)
    } else {
        None
    }
}

struct PreparedItem<'a> {
    item: &'a ItemRecord,
    key_norm: String,
    title_norm: String,
    authors_norm: Vec<String>,
    year_norm: String,
    tags_norm: Vec<String>,
    collection_paths: Vec<String>,
    collection_paths_norm: Vec<String>,
}

impl<'a> PreparedItem<'a> {
    fn new(item: &'a ItemRecord, collection_path_cache: &HashMap<i64, String>) -> Self {
        let mut collection_paths = Vec::with_capacity(item.collection_ids.len());
        let mut collection_paths_norm = Vec::with_capacity(item.collection_ids.len());
        for cid in &item.collection_ids {
            if let Some(path) = collection_path_cache.get(cid) {
                collection_paths.push(path.clone());
                collection_paths_norm.push(normalize(path));
            }
        }
        Self {
            item,
            key_norm: normalize(&item.citation_key),
            title_norm: normalize(&item.title),
            authors_norm: item.authors.iter().map(|a| normalize(a)).collect(),
            year_norm: normalize(&item.year),
            tags_norm: item.tags.iter().map(|t| normalize(t)).collect(),
            collection_paths,
            collection_paths_norm,
        }
    }

    fn match_clause(&self, clause: &QueryClause) -> Option<u64> {
        let v = clause.value.as_str();
        match clause.field {
            ClauseField::Key => score_field(&self.key_norm, v, 60),
            ClauseField::Title => score_field(&self.title_norm, v, 50),
            ClauseField::Author => self
                .authors_norm
                .iter()
                .filter_map(|a| score_field(a, v, 40))
                .max(),
            ClauseField::Year => matches_year(&self.year_norm, v).then_some(30),
            ClauseField::Tag => self
                .tags_norm
                .iter()
                .filter_map(|t| score_field(t, v, 35))
                .max(),
            ClauseField::Collection => self
                .collection_paths_norm
                .iter()
                .filter_map(|c| score_field(c, v, 35))
                .max(),
            ClauseField::Any => [
                score_field(&self.key_norm, v, 60),
                score_field(&self.title_norm, v, 50),
                self.authors_norm
                    .iter()
                    .filter_map(|a| score_field(a, v, 40))
                    .max(),
                matches_year(&self.year_norm, v).then_some(25),
            ]
            .into_iter()
            .flatten()
            .max(),
        }
    }
}

pub fn execute_search(
    store: &ZoteroStore,
    request_id: u64,
    query: &str,
    scope: &SearchScope,
    collection_id: Option<i64>,
    tag: Option<&str>,
    limit: usize,
) -> SearchResponse {
    let scope_library_id = store.resolve_scope_library_id(scope);
    let clauses = parse_query(query);
    let tag_filter_norm = tag.map(str::trim).filter(|s| !s.is_empty()).map(normalize);
    let allowed_collections: Option<HashSet<i64>> =
        collection_id.map(|cid| store.collection_subtree(cid));

    let collection_path_cache: HashMap<i64, String> = store
        .collections
        .keys()
        .map(|&id| (id, store.collection_path(id)))
        .collect();

    // Filter items by library scope and compute scope-level facets.
    let mut scoped_items: Vec<&ItemRecord> = Vec::new();
    let mut collection_counts: HashMap<i64, usize> = HashMap::new();
    let mut tag_counts: HashMap<String, (String, usize)> = HashMap::new();

    for item in store.items.values() {
        if let Some(lib_id) = scope_library_id
            && item.library_id != lib_id
        {
            continue;
        }
        scoped_items.push(item);

        for &cid in &item.collection_ids {
            *collection_counts.entry(cid).or_default() += 1;
        }
        let mut seen_tags = HashSet::new();
        for t in &item.tags {
            let norm = normalize(t);
            if !norm.is_empty() && seen_tags.insert(norm.clone()) {
                tag_counts
                    .entry(norm)
                    .and_modify(|(_, count)| *count += 1)
                    .or_insert_with(|| (t.clone(), 1));
            }
        }
    }

    let total_in_scope = scoped_items.len();

    // Apply collection filter, tag filter, and query clauses.
    let mut scored: Vec<(u64, i32, PreparedItem<'_>)> = Vec::new();
    for item in scoped_items {
        if let Some(allowed) = &allowed_collections
            && !item.collection_ids.iter().any(|cid| allowed.contains(cid))
        {
            continue;
        }
        let prepared = PreparedItem::new(item, &collection_path_cache);
        if let Some(tag_norm) = &tag_filter_norm
            && !prepared.tags_norm.iter().any(|t| t == tag_norm)
        {
            continue;
        }

        let mut total_score = 0u64;
        let mut matched = true;
        for clause in &clauses {
            let hit = prepared.match_clause(clause);
            if clause.negated {
                if hit.is_some() {
                    matched = false;
                    break;
                }
            } else if let Some(score) = hit {
                total_score += score;
            } else {
                matched = false;
                break;
            }
        }
        if !matched {
            continue;
        }

        let year_sort = item
            .year
            .trim()
            .get(..4)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        scored.push((total_score, year_sort, prepared));
    }

    scored.sort_by(|a, b| {
        Reverse(a.0)
            .cmp(&Reverse(b.0))
            .then_with(|| Reverse(a.1).cmp(&Reverse(b.1)))
            .then_with(|| a.2.title_norm.cmp(&b.2.title_norm))
            .then_with(|| a.2.item.id.cmp(&b.2.item.id))
    });

    let total_matches = scored.len();
    let max_items = if limit == 0 { 80 } else { limit };
    let hits = scored
        .into_iter()
        .take(max_items)
        .map(|(_, _, p)| SearchHit {
            id: p.item.id,
            library_id: p.item.library_id,
            library_name: store.library_name(p.item.library_id),
            citation_key: p.item.citation_key.clone(),
            title: p.item.title.clone(),
            authors: p.item.authors.clone(),
            year: p.item.year.clone(),
            item_type: p.item.item_type.clone(),
            tags: p.item.tags.clone(),
            collections: p.collection_paths,
        })
        .collect();

    let mut collections: Vec<CollectionFacet> = store
        .collections
        .values()
        .filter(|col| scope_library_id.is_none_or(|lib_id| col.library_id == lib_id))
        .map(|col| {
            let subtree = store.collection_subtree(col.id);
            let count = subtree
                .iter()
                .filter_map(|cid| collection_counts.get(cid))
                .sum();
            CollectionFacet {
                id: col.id,
                library_id: col.library_id,
                name: col.name.clone(),
                path: collection_path_cache
                    .get(&col.id)
                    .cloned()
                    .unwrap_or_else(|| col.name.clone()),
                count,
            }
        })
        .collect();
    collections.sort_by(|a, b| {
        a.path
            .to_lowercase()
            .cmp(&b.path.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut tags: Vec<TagFacet> = tag_counts
        .into_values()
        .map(|(name, count)| TagFacet { name, count })
        .collect();
    tags.sort_by(|a, b| {
        Reverse(a.count)
            .cmp(&Reverse(b.count))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    SearchResponse {
        request_id,
        total_matches,
        total_in_scope,
        hits,
        libraries: store.sorted_libraries(),
        current_library_id: store.current_library_id,
        collections,
        tags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CollectionRecord, LibraryRecord};

    fn fixture_store() -> ZoteroStore {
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
                    name: "Lab Group".into(),
                    is_user_library: false,
                },
            ],
            Some(1),
            vec![
                CollectionRecord {
                    id: 10,
                    library_id: 1,
                    parent_id: None,
                    name: "NLP".into(),
                },
                CollectionRecord {
                    id: 11,
                    library_id: 1,
                    parent_id: Some(10),
                    name: "Attention".into(),
                },
            ],
            vec![
                ItemRecord {
                    id: 1,
                    library_id: 1,
                    citation_key: "vaswani2017".into(),
                    title: "Attention Is All You Need".into(),
                    authors: vec!["Vaswani, Ashish".into(), "Shazeer, Noam".into()],
                    year: "2017".into(),
                    item_type: "conferencePaper".into(),
                    collection_ids: vec![11],
                    tags: vec!["transformer".into(), "read".into()],
                },
                ItemRecord {
                    id: 2,
                    library_id: 1,
                    citation_key: "lin2022survey".into(),
                    title: "A Survey of Transformers".into(),
                    authors: vec!["Lin, Tianyang".into()],
                    year: "2022".into(),
                    item_type: "journalArticle".into(),
                    collection_ids: vec![10],
                    tags: vec!["transformer".into(), "survey".into()],
                },
                ItemRecord {
                    id: 3,
                    library_id: 2,
                    citation_key: "muller2024".into(),
                    title: "Müller Networks for Graphics".into(),
                    authors: vec!["Müller, Thomas".into()],
                    year: "2024".into(),
                    item_type: "conferencePaper".into(),
                    collection_ids: vec![],
                    tags: vec!["graphics".into()],
                },
            ],
        );
        store
    }

    #[test]
    fn supports_field_combinations_exclusion_and_diacritic_folding() {
        let store = fixture_store();

        // Field combination + negation
        let res = execute_search(
            &store,
            1,
            "tag:transformer -survey year:<=2020",
            &SearchScope::All,
            None,
            None,
            50,
        );
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].citation_key, "vaswani2017");

        // Diacritic folding (muller matches Müller)
        let res = execute_search(
            &store,
            2,
            "author:muller",
            &SearchScope::All,
            None,
            None,
            50,
        );
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].id, 3);
    }

    #[test]
    fn filters_by_library_scope_recursive_collection_and_tag() {
        let store = fixture_store();

        // Current library (1) excludes Group library (2)
        let res = execute_search(&store, 1, "", &SearchScope::Current, None, None, 50);
        assert_eq!(res.total_in_scope, 2);
        assert_eq!(res.hits.len(), 2);

        // Parent collection (10 = NLP) includes child collection (11 = NLP / Attention)
        let res = execute_search(&store, 2, "", &SearchScope::All, Some(10), None, 50);
        assert_eq!(res.hits.len(), 2);

        // Specific tag filter
        let res = execute_search(&store, 3, "", &SearchScope::All, Some(10), Some("read"), 50);
        assert_eq!(res.hits.len(), 1);
        assert_eq!(res.hits[0].id, 1);
    }
}
