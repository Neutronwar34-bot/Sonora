//! Search and search suggestions.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sonora_common::{ArtistRef, ShelfItem};
use specta::Type;

use crate::nav::arr;
use crate::parse::items::{parse_card, parse_list_item};
use crate::{nav, nav_str};

/// Result filters. `None` (no filter) returns the mixed "top results" page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SearchFilter {
    Songs,
    Videos,
    Albums,
    Artists,
    CommunityPlaylists,
    FeaturedPlaylists,
}

impl SearchFilter {
    /// Protobuf-encoded `params`, taken from ytmusicapi (`get_search_params`).
    pub fn params(self) -> &'static str {
        match self {
            Self::Songs => "EgWKAQIIAWoMEA4QChADEAQQCRAF",
            Self::Videos => "EgWKAQIQAWoMEA4QChADEAQQCRAF",
            Self::Albums => "EgWKAQIYAWoMEA4QChADEAQQCRAF",
            Self::Artists => "EgWKAQIgAWoMEA4QChADEAQQCRAF",
            Self::CommunityPlaylists => "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU%3D",
            Self::FeaturedPlaylists => "EgeKAQQoADgBagwQDhAKEAMQBBAJEAU%3D",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Songs => "songs",
            Self::Videos => "videos",
            Self::Albums => "albums",
            Self::Artists => "artists",
            Self::CommunityPlaylists => "community_playlists",
            Self::FeaturedPlaylists => "featured_playlists",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct SearchPage {
    /// The highlighted "top result" (unfiltered search only).
    pub top: Option<ShelfItem>,
    pub items: Vec<ShelfItem>,
    /// Token for the next page (filtered search only).
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Suggestions {
    /// Query completions, in display order.
    pub queries: Vec<String>,
    /// Direct matches (artists, songs, albums) shown under the completions.
    pub items: Vec<ShelfItem>,
}

const MRLIR: &str = "musicResponsiveListItemRenderer";

/// Parses list items, logging how many couldn't be understood.
fn parse_items(contents: &[Value], has_type_prefix: bool, out: &mut Vec<ShelfItem>) {
    let mut skipped = 0usize;
    for entry in contents {
        let Some(item) = entry.get(MRLIR) else {
            continue;
        };
        match parse_list_item(item, has_type_prefix) {
            Some(parsed) => out.push(parsed),
            None => skipped += 1,
        }
    }
    if skipped > 0 {
        tracing::debug!(
            skipped,
            "search items not parsed (unsupported type or new layout)"
        );
    }
}

fn shelf_continuation(shelf: &Value) -> Option<String> {
    nav_str!(
        shelf,
        "continuations",
        0,
        "nextContinuationData",
        "continuation"
    )
    .map(str::to_owned)
}

/// The artist a top-result card is about, when the card is an artist or profile.
fn card_owner(card: &Value) -> Option<ArtistRef> {
    let run = nav!(card, "title", "runs", 0)?;
    let browse = nav!(run, "navigationEndpoint", "browseEndpoint")?;
    let page = nav_str!(
        browse,
        "browseEndpointContextSupportedConfigs",
        "browseEndpointContextMusicConfig",
        "pageType"
    )?;
    let id = match page {
        "MUSIC_PAGE_TYPE_ARTIST" => browse
            .get("browseId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        "MUSIC_PAGE_TYPE_USER_CHANNEL" => None,
        _ => return None,
    };
    Some(ArtistRef {
        id,
        name: run.get("text")?.as_str()?.to_owned(),
    })
}

/// Parses the first page of a search response.
pub fn parse_search(json: &Value, filtered: bool) -> SearchPage {
    let root = nav!(
        json,
        "contents",
        "tabbedSearchResultsRenderer",
        "tabs",
        0,
        "tabRenderer",
        "content"
    )
    .or_else(|| json.get("contents"));
    let sections = arr(root.and_then(|r| nav!(r, "sectionListRenderer", "contents")));

    let mut page = SearchPage::default();
    for section in sections {
        if let Some(card) = section.get("musicCardShelfRenderer") {
            let mut card_items = Vec::new();
            parse_items(arr(card.get("contents")), true, &mut card_items);
            // Items under an artist/profile card omit the artist: it's the card's title.
            if let Some(owner) = card_owner(card) {
                for item in &mut card_items {
                    match item {
                        ShelfItem::Track(t) if t.artists.is_empty() => {
                            t.artists.push(owner.clone())
                        }
                        ShelfItem::Album(a) if a.artists.is_empty() => {
                            a.artists.push(owner.clone())
                        }
                        _ => {}
                    }
                }
            }
            // Profiles and podcasts aren't supported: promote the card's first item instead.
            page.top =
                parse_card(card).or_else(|| (!card_items.is_empty()).then(|| card_items.remove(0)));
            page.items.extend(card_items);
        } else if let Some(shelf) = section.get("musicShelfRenderer") {
            parse_items(arr(shelf.get("contents")), !filtered, &mut page.items);
            if filtered && page.continuation.is_none() {
                page.continuation = shelf_continuation(shelf);
            }
        } else if let Some(items) = section.get("itemSectionRenderer") {
            parse_items(arr(items.get("contents")), !filtered, &mut page.items);
        }
    }
    page
}

/// Parses a continuation page of a filtered search (old and new layouts).
pub fn parse_search_continuation(json: &Value) -> SearchPage {
    let mut page = SearchPage::default();
    if let Some(shelf) = nav!(json, "continuationContents", "musicShelfContinuation") {
        parse_items(arr(shelf.get("contents")), false, &mut page.items);
        page.continuation = shelf_continuation(shelf);
        return page;
    }
    for cmd in arr(json.get("onResponseReceivedCommands")) {
        let items = arr(nav!(
            cmd,
            "appendContinuationItemsAction",
            "continuationItems"
        ));
        parse_items(items, false, &mut page.items);
        page.continuation = items.iter().find_map(|i| {
            nav_str!(
                i,
                "continuationItemRenderer",
                "continuationEndpoint",
                "continuationCommand",
                "token"
            )
            .map(str::to_owned)
        });
    }
    page
}

pub fn parse_suggestions(json: &Value) -> Suggestions {
    let mut out = Suggestions::default();
    for section in arr(json.get("contents")) {
        for entry in arr(nav!(
            section,
            "searchSuggestionsSectionRenderer",
            "contents"
        )) {
            let renderer = entry
                .get("searchSuggestionRenderer")
                .or_else(|| entry.get("historySuggestionRenderer"));
            if let Some(q) =
                renderer.and_then(|r| nav_str!(r, "navigationEndpoint", "searchEndpoint", "query"))
            {
                out.queries.push(q.to_owned());
            } else if let Some(item) = entry.get(MRLIR).and_then(|i| parse_list_item(i, true)) {
                out.items.push(item);
            }
        }
    }
    out
}

/// Cache key for a search: normalized query plus filter and locale.
pub fn cache_key(query: &str, filter: Option<SearchFilter>, hl: &str, gl: &str) -> String {
    let q = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    format!(
        "search:{hl}:{gl}:{}:{q}",
        filter.map_or("all", SearchFilter::as_str)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_normalizes_query() {
        assert_eq!(
            cache_key("  Bad   BUNNY ", Some(SearchFilter::Songs), "es", "ES"),
            "search:es:ES:songs:bad bunny"
        );
    }
}
