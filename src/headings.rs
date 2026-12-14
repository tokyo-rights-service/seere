//! Source coordinates are UI metadata. Never include them in the column
//! names used for export, clipboard records or matching tables.
use crate::engine::Table;

#[derive(Clone, Copy)]
pub struct Headings<'a> {
    pub names: &'a [String],
    pub first: usize,
    pub excel: bool,
}

impl<'a> From<&'a Table> for Headings<'a> {
    fn from(table: &'a Table) -> Self {
        Self {
            names: &table.names,
            first: table.first_column,
            excel: !table.sheets.is_empty(),
        }
    }
}

impl Headings<'_> {
    pub fn position(&self, index: usize) -> String {
        let n = self.first + index;
        if self.excel {
            format!("C{n} ({})", letters(n))
        } else {
            n.to_string()
        }
    }
}

pub fn letters(mut n: usize) -> String {
    let mut result = String::new();
    while n > 0 {
        n -= 1;
        result.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_references_follow_original_positions() {
        let mut headings = Headings {
            names: &[],
            first: 1,
            excel: true,
        };
        for (index, expected) in [
            (0, "C1 (A)"),
            (25, "C26 (Z)"),
            (26, "C27 (AA)"),
            (701, "C702 (ZZ)"),
            (702, "C703 (AAA)"),
            (16383, "C16384 (XFD)"),
        ] {
            assert_eq!(headings.position(index), expected);
        }
        headings.first = 26;
        assert_eq!(headings.position(1), "C27 (AA)");
        headings.excel = false;
        assert_eq!(headings.position(0), "26");
        assert_eq!(headings.position(1), "27");
    }
}
