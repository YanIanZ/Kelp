//! Pagination over any ordered sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Zero-based, clamped to the last page.
    pub number: usize,
    pub pages: usize,
    pub total: usize,
}

impl<T> Page<T> {
    pub fn has_previous(&self) -> bool {
        self.number > 0
    }
    pub fn has_next(&self) -> bool {
        self.number + 1 < self.pages
    }
}

/// Clones only the visible items. There is always at least one page.
pub fn paginate<T: Clone>(items: &[T], number: usize, size: usize) -> Page<T> {
    let size = size.max(1);
    let pages = items.len().div_ceil(size).max(1);
    let number = number.min(pages - 1);
    let start = number * size;
    Page {
        items: items[start..(start + size).min(items.len())].to_vec(),
        number,
        pages,
        total: items.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_clamp() {
        let p = paginate(&[1, 2, 3, 4, 5], 99, 2);
        assert_eq!((p.items, p.number, p.pages), (vec![5], 2, 3));
        let p = paginate::<u8>(&[], 0, 0);
        assert!(p.items.is_empty() && !p.has_next() && !p.has_previous());
    }
}
