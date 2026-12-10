use super::parse::{Feed, Sitemap};
use crate::Entry;

/// Each feed item with a link, in feed order.
pub(super) fn feed(feed: &Feed) -> Vec<Entry> {
    feed.items
        .iter()
        .filter(|item| !item.link.trim().is_empty())
        .map(|item| Entry {
            url: item.link.trim().to_owned(),
            title: present(&item.title),
            updated: present(&item.updated).or_else(|| present(&item.date)),
            is_sitemap: false,
        })
        .collect()
}

/// Each address of a sitemap, or each sitemap of a sitemap index, in document order.
pub(super) fn sitemap(sitemap: &Sitemap) -> Vec<Entry> {
    sitemap
        .locations
        .iter()
        .map(|location| Entry {
            url: location.loc.clone(),
            title: None,
            updated: present(&location.lastmod),
            is_sitemap: sitemap.index,
        })
        .collect()
}

fn present(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}
