use std::fmt;

use typed_index_collections::TiVec;

pub struct Rows<I, T> {
    items: Vec<T>,
    ends: TiVec<I, usize>,
}

impl<I: From<usize> + Into<usize> + Copy, T> Rows<I, T> {
    pub fn grouped(rows: usize, pairs: impl IntoIterator<Item = (I, T)>) -> Self {
        let mut pairs = pairs.into_iter().collect::<Vec<_>>();
        pairs.sort_by_key(|&(row, _)| row.into());
        let mut ends = TiVec::from(vec![0; rows]);
        pairs.iter().for_each(|&(row, _)| ends[row] += 1);
        ends.iter_mut().fold(0, |total, end| {
            *end += total;
            *end
        });
        Self {
            items: pairs.into_iter().map(|(_, item)| item).collect(),
            ends,
        }
    }

    #[must_use]
    pub fn get(&self, row: I) -> &[T] {
        let start = row
            .into()
            .checked_sub(1)
            .map_or(0, |previous| self.ends[I::from(previous)]);
        &self.items[start..self.ends[row]]
    }

    pub fn keys(&self) -> impl Iterator<Item = I> {
        self.ends.keys()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.ends.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }
}

impl<I: From<usize> + Into<usize> + Copy, T: fmt::Debug> fmt::Debug for Rows<I, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.keys().map(|row| self.get(row))).finish()
    }
}

impl<I: From<usize> + Into<usize> + Copy, T, R: IntoIterator<Item = T>> FromIterator<R> for Rows<I, T> {
    fn from_iter<Rs: IntoIterator<Item = R>>(rows: Rs) -> Self {
        let mut items = Vec::new();
        let ends = rows
            .into_iter()
            .map(|row| {
                items.extend(row);
                items.len()
            })
            .collect();
        Self { items, ends }
    }
}
