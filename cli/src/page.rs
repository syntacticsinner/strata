//! Shared offset pagination for in-memory result lists.
//!
//! `--limit N` / `--cursor N` follow the `strata findings` convention:
//! `cursor` is the zero-based offset to start at (default 0) and `limit`
//! caps the page size. Callers slice a deterministically ordered list
//! (fact `id` order, sorted findings, …) so pages are stable across
//! invocations against the same store.

use strata_core::result::PageInfo;

/// One page of an in-memory list under offset pagination.
#[derive(Debug, Clone)]
pub struct Page {
    /// Index of the first returned item in the full list.
    pub start: usize,
    /// Number of items returned.
    pub returned: usize,
    /// Total items before pagination.
    pub total: usize,
    /// Whether items remain beyond this page.
    pub truncated: bool,
    /// Offset cursor for the next page, when `truncated`.
    pub next_cursor: Option<String>,
}

impl Page {
    /// Slice `items` into the requested page, returning the page
    /// metadata and the page's slice.
    pub fn slice<T>(items: &[T], limit: Option<usize>, cursor: Option<usize>) -> (Self, &[T]) {
        let total = items.len();
        let start = cursor.unwrap_or(0).min(total);
        // `--limit 0` is an empty final page: reporting `truncated`
        // with an unchanged `next_cursor` would loop paged clients.
        if limit == Some(0) {
            return (
                Page {
                    start,
                    returned: 0,
                    total,
                    truncated: false,
                    next_cursor: None,
                },
                &items[start..start],
            );
        }
        let end = match limit {
            Some(l) => start.saturating_add(l).min(total),
            None => total,
        };
        let truncated = end < total;
        (
            Page {
                start,
                returned: end - start,
                total,
                truncated,
                next_cursor: truncated.then(|| end.to_string()),
            },
            &items[start..end],
        )
    }

    /// Whether the caller asked for pagination at all.
    pub fn requested(limit: Option<usize>, cursor: Option<usize>) -> bool {
        limit.is_some() || cursor.is_some()
    }

    /// The `strata-result/1` `page` payload for this page.
    pub fn info(&self, limit: Option<usize>) -> PageInfo {
        PageInfo {
            limit,
            returned: self.returned,
            truncated: self.truncated,
            cursor: self.next_cursor.clone(),
        }
    }

    /// Text-mode suffix describing the shown range, e.g.
    /// `" (showing 11–20)"` — empty when pagination was not requested.
    pub fn range_suffix(&self, requested: bool) -> String {
        if requested && self.returned > 0 {
            format!(
                " (showing {}–{})",
                self.start + 1,
                self.start + self.returned
            )
        } else {
            String::new()
        }
    }

    /// Text-mode trailing line pointing at the next page, when any.
    pub fn more_line(&self, item_label: &str) -> Option<String> {
        self.truncated.then(|| {
            format!(
                "  ... {} more {} (use --cursor {})",
                self.total - self.start - self.returned,
                item_label,
                self.start + self.returned
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_pages_offset_list() {
        let items = [1, 2, 3, 4, 5];
        let (p, s) = Page::slice(&items, Some(2), None);
        assert_eq!(s, &[1, 2]);
        assert_eq!(p.start, 0);
        assert_eq!(p.returned, 2);
        assert_eq!(p.total, 5);
        assert!(p.truncated);
        assert_eq!(p.next_cursor.as_deref(), Some("2"));

        let (p, s) = Page::slice(&items, Some(2), Some(2));
        assert_eq!(s, &[3, 4]);
        assert_eq!(p.next_cursor.as_deref(), Some("4"));

        let (p, s) = Page::slice(&items, Some(2), Some(4));
        assert_eq!(s, &[5]);
        assert!(!p.truncated);
        assert!(p.next_cursor.is_none());

        // Cursor past the end clamps to an empty final page.
        let (p, s) = Page::slice(&items, Some(2), Some(99));
        assert!(s.is_empty());
        assert_eq!(p.start, 5);
        assert_eq!(p.returned, 0);
        assert!(!p.truncated);

        // No limit returns everything from the cursor.
        let (p, s) = Page::slice(&items, None, Some(3));
        assert_eq!(s, &[4, 5]);
        assert_eq!(p.returned, 2);
        assert!(!p.truncated);

        // `--limit 0` is an empty final page — the cursor must not
        // point back at the same offset (AUDIT-CLI-005).
        let (p, s) = Page::slice(&items, Some(0), Some(2));
        assert!(s.is_empty());
        assert_eq!(p.returned, 0);
        assert!(!p.truncated);
        assert!(p.next_cursor.is_none());
    }
}
