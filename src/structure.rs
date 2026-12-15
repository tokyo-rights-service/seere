//! Streaming structural hints. Only fixed-size row summaries are retained,
//! never record contents. The ranges are suggestions over the full source.
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Data,
    Metadata,
    Suspect,
    All,
}

impl Kind {
    pub fn label(self, number: usize) -> String {
        match self {
            Self::Data => trf!("表{number}", "Table {number}", "表{number}", "표 {number}"),
            Self::Metadata => trf!(
                "付帯情報{number}",
                "Metadata {number}",
                "附加信息{number}",
                "부가 정보 {number}"
            ),
            Self::Suspect => trf!(
                "要確認{number}",
                "Review {number}",
                "待确认{number}",
                "확인 필요 {number}"
            ),
            Self::All => tr!("全体", "Full view", "全部", "전체").into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub label: String,
    /// Inclusive source positions, not compacted row indices.
    pub start: u64,
    pub end: u64,
    pub first: usize,
    pub last: usize,
    pub headers: usize,
    /// Optional inclusive source positions omitted by a manual range edit.
    pub exclude: Option<(u64, u64)>,
    pub kind: Kind,
}

const PREVIEW: usize = 24;
const MAX_PARTS: usize = 256;

#[derive(Copy, Clone, Debug)]
struct Shape {
    line: u64,
    first: usize,
    last: usize,
    filled: usize,
    numbers: usize,
    heading: Option<u64>,
}

fn looks_numeric(text: &str) -> bool {
    let s = text.strip_prefix(['+', '-']).unwrap_or(text);
    let mut digits = false;
    let mut point = false;
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => digits = true,
            b'.' if !point => point = true,
            _ => return false,
        }
    }
    digits
}

impl Shape {
    fn new(excel: bool, line: u64, values: &[Option<String>]) -> Self {
        let mut first = None;
        let mut last = 0;
        let mut filled = 0;
        let mut numbers = 0;
        for (i, cell) in values.iter().enumerate() {
            let Some(s) = cell.as_deref().filter(|s| !s.is_empty()) else {
                continue;
            };
            first.get_or_insert(i + 1);
            last = i + 1;
            filled += 1;
            numbers += usize::from(looks_numeric(s));
        }
        // A quoted empty field or trailing separator in text is a real field.
        // XLSX's reader can pad cells to an earlier, wider section.
        if !excel {
            first = Some(1);
            last = values.len();
        }
        let heading = (filled >= 2 && numbers == 0).then(|| {
            let mut h = DefaultHasher::new();
            values[..last].hash(&mut h);
            h.finish()
        });
        Self {
            line,
            first: first.unwrap_or(1),
            last: last.max(1),
            filled,
            numbers,
            heading,
        }
    }
}

// Text width changes are exact. In a worksheet a missing value anywhere,
// including in the last column, is normal and cannot define a boundary.
struct Block {
    first: usize,
    last: usize,
    end: u64,
    count: u64,
    prefix: Vec<Shape>,
    heading: Option<u64>,
    numeric_seen: bool,
    sparse_break: bool,
}

impl Block {
    fn new(row: Shape, sparse_break: bool) -> Self {
        Self {
            first: row.first,
            last: row.last,
            end: row.line,
            count: 1,
            prefix: vec![row],
            heading: row.heading,
            numeric_seen: row.numbers > 0,
            sparse_break,
        }
    }

    fn push(&mut self, row: Shape) {
        self.first = self.first.min(row.first);
        self.last = self.last.max(row.last);
        self.end = row.line;
        self.count += 1;
        if self.prefix.len() < PREVIEW {
            // Prefer a densely populated header over a sparse title.
            if row.heading.is_some() && self.prefix.iter().all(|p| p.filled < row.filled) {
                self.heading = row.heading;
            }
            self.prefix.push(row);
        }
        self.numeric_seen |= row.numbers > 0;
    }

    // Find an optional title block and one or two header rows. Require both
    // a change in density and evidence from the following records before
    // reinterpreting the start of an otherwise ordinary worksheet.
    fn leading(&self) -> (usize, usize) {
        let rows = &self.prefix;
        for (idx, pair) in rows.windows(2).enumerate() {
            let [header, body] = pair else { unreachable!() };
            if header.heading.is_none()
                || body.numbers == 0
                || header.filled * 2 < body.filled
                || header.last.abs_diff(body.last) > 1
            {
                continue;
            }
            if idx == 0 {
                return (0, 1);
            }
            let above = rows[idx - 1];
            let extra = usize::from(
                above.heading.is_some()
                    && above.filled < header.filled
                    && above.last == header.last
                    && above.first.abs_diff(header.first) <= 1,
            );
            let start = idx - extra;
            if body.filled >= 2
                && rows[..start].iter().all(|r| r.filled < header.filled)
                && rows
                    .get(idx + 2)
                    .is_none_or(|next| next.numbers > 0 && next.filled >= 2)
            {
                return (start, 1 + extra);
            }
            break;
        }
        (0, 1)
    }
}

pub struct Detector {
    excel: bool,
    blocks: Vec<Block>,
    overflow: bool,
    previous_multiline: bool,
    // Delay a possible trailing summary until EOF confirms it is isolated.
    tail: Option<Shape>,
}

impl Detector {
    pub fn new(excel: bool) -> Self {
        Self {
            excel,
            blocks: Vec::new(),
            overflow: false,
            previous_multiline: false,
            tail: None,
        }
    }

    pub fn observe(&mut self, line: u64, values: &[Option<String>]) {
        let row = Shape::new(self.excel, line, values);
        // A line number jump can also be caused by a quoted newline.
        // Ignore that ambiguous signal rather than consuming a possible data row.
        let multiline = self.previous_multiline;
        self.previous_multiline = !self.excel
            && values
                .iter()
                .flatten()
                .any(|s| s.as_bytes().contains(&10) || s.as_bytes().contains(&13));
        let can_add = self.blocks.len() < MAX_PARTS;
        let Some(prev) = self.blocks.last_mut() else {
            self.blocks.push(Block::new(row, false));
            return;
        };
        if let Some(last) = self.tail.take() {
            prev.push(last);
        }
        let gap = !multiline && line.saturating_sub(prev.end) > 1;
        let different = !self.excel && row.last != prev.last;
        let repeated = row.heading.is_some()
            && row.heading == prev.heading
            && prev.count >= 2
            && (prev.numeric_seen || gap);
        let heading = gap && row.heading.is_some() && prev.count >= 2 && prev.numeric_seen;
        let sparse = gap
            && self.excel
            && prev.count >= 3
            && row.numbers > 0
            && row.numbers < row.filled
            && row.filled * 2 < prev.last + 1 - prev.first;
        if can_add
            && gap
            && !different
            && !sparse
            && prev.count >= 2
            && prev.numeric_seen
            && row.numbers > 0
            && row.numbers < row.filled
        {
            self.tail = Some(row);
            return;
        }
        if different || repeated || heading || sparse {
            if can_add {
                self.blocks.push(Block::new(row, sparse));
                return;
            }
            // A densely interleaved or malformed export must not allocate one
            // object per record. Keep the remainder as a single review range.
            self.overflow = true;
        }
        prev.push(row);
    }

    pub fn finish(mut self) -> Vec<Part> {
        if let Some(row) = self.tail {
            self.blocks.push(Block::new(row, false));
        }
        // A gap followed by a text value and just one regular record
        // is weak evidence of a new header. Preserve both as data.
        let mut merged: Vec<Block> = Vec::new();
        for b in self.blocks {
            if let Some(prev) = merged.last_mut()
                && b.count == 2
                && prev.numeric_seen
                && b.prefix[0].heading.is_some()
                && b.prefix[0].heading != prev.heading
                && b.last == prev.last
                && b.prefix[0].line > prev.end + 1
                && b.prefix[1].numbers > 0
                && prev
                    .prefix
                    .iter()
                    .skip(1)
                    .any(|r| r.numbers == b.prefix[1].numbers && r.filled == b.prefix[1].filled)
            {
                for row in b.prefix {
                    prev.push(row);
                }
            } else {
                merged.push(b);
            }
        }
        self.blocks = merged;
        let mut parts = Vec::new();
        let mut labels = [0usize; 3];
        let main_width = self
            .blocks
            .iter()
            .filter(|b| b.count >= 2)
            .map(|b| b.last + 1 - b.first)
            .max()
            .unwrap_or(1);
        let mut append = |start, end, first, last, headers, kind| {
            if parts.len() == MAX_PARTS {
                let tail: &mut Part = parts.last_mut().unwrap();
                tail.end = end;
                tail.first = tail.first.min(first);
                tail.last = tail.last.max(last);
                tail.headers = 0;
                tail.kind = Kind::Suspect;
                tail.label = tr!(
                    "要確認（残りの行）",
                    "Review (remaining rows)",
                    "待确认（剩余行）",
                    "확인 필요 (나머지 행)"
                )
                .into();
                return;
            }
            let idx = match kind {
                Kind::Data => 0,
                Kind::Metadata => 1,
                Kind::Suspect => 2,
                Kind::All => unreachable!(),
            };
            labels[idx] += 1;
            parts.push(Part {
                label: kind.label(labels[idx]),
                start,
                end,
                first,
                last,
                headers,
                exclude: None,
                kind,
            });
        };
        for (i, b) in self.blocks.iter().enumerate() {
            let start = b.prefix[0];
            let prev = i.checked_sub(1).map(|j| &self.blocks[j]);
            let next = self.blocks.get(i + 1);
            let same_neighbors = matches!((prev, next), (Some(l), Some(r)) if l.last == r.last);
            let short_info = !self.excel
                && b.last <= 2
                && b.last * 2 <= main_width
                && b.count <= PREVIEW as u64
                && (!b.numeric_seen || start.numbers > 0);
            let sparse_info = b.sparse_break && b.prefix.iter().all(|r| r.filled * 2 < main_width);
            // A single short or long record followed by the original width
            // usually interrupts a table. Keep its next row even for text-only
            // data, unless we recognize the preceding table's heading.
            let continuation = !self.excel
                && i >= 2
                && self.blocks[i - 1].count == 1
                && self.blocks[i - 2].count >= 2
                && self.blocks[i - 2].last == b.last
                && (start.heading.is_none() || start.heading != self.blocks[i - 2].heading);
            let (title, heads) = if self.excel { b.leading() } else { (0, 1) };
            let mut first = b.first;
            let mut last = b.last;
            let mut heads = heads;
            let kind = if self.overflow && next.is_none() {
                Kind::Suspect
            } else if self.blocks.len() == 1 || title > 0 {
                Kind::Data
            } else if self.tail.is_some() && next.is_none() {
                Kind::Suspect
            } else if continuation {
                heads = 0;
                Kind::Data
            } else if b.count == 1 {
                if !same_neighbors && (next.is_some() && b.last * 2 <= main_width || b.sparse_break)
                {
                    Kind::Metadata
                } else {
                    Kind::Suspect
                }
            } else if sparse_info || short_info {
                Kind::Metadata
            } else {
                // Don't consume a data record as a heading after a malformed
                // line or across a transition to an unlabelled numeric block.
                if i > 0 && start.numbers > 0 {
                    heads = 0;
                }
                Kind::Data
            };
            if title > 0 && kind == Kind::Data {
                let meta = &b.prefix[..title];
                append(
                    start.line,
                    meta.last().unwrap().line,
                    meta.iter().map(|s| s.first).min().unwrap(),
                    meta.iter().map(|s| s.last).max().unwrap(),
                    0,
                    Kind::Metadata,
                );
                // Keep all columns that may have occurred after the prefix.
                if b.count <= PREVIEW as u64 {
                    first = b.prefix[title..].iter().map(|s| s.first).min().unwrap();
                    last = b.prefix[title..].iter().map(|s| s.last).max().unwrap();
                }
                append(b.prefix[title].line, b.end, first, last, heads, kind);
            } else {
                append(
                    start.line,
                    b.end,
                    first,
                    last,
                    if kind == Kind::Data { heads } else { 0 },
                    kind,
                );
            }
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Symbols stand for structural roles only. A dot denotes a missing cell.
    fn shape(pattern: &str) -> Vec<Option<String>> {
        pattern
            .chars()
            .enumerate()
            .map(|(i, c)| match c {
                '.' => None,
                'N' => Some("42".into()),
                c => Some(format!("{c}-{i}")),
            })
            .collect()
    }

    fn ranges(parts: &[Part]) -> Vec<(u64, u64, usize, Kind)> {
        parts
            .iter()
            .map(|p| (p.start, p.end, p.headers, p.kind))
            .collect()
    }

    #[test]
    fn text_bookends_and_two_distinct_schemas() {
        let mut d = Detector::new(false);
        for (i, pattern) in [
            "AA", "BB", "CC", "DD", "HHHHHH", "TNTNTN", "TTTNTN", "TN", "HHHH", "TNNN", "TNNN",
        ]
        .iter()
        .enumerate()
        {
            d.observe(i as u64 + 1, &shape(pattern));
        }
        let parts = d.finish();
        assert_eq!(
            ranges(&parts),
            [
                (1, 4, 0, Kind::Metadata),
                (5, 7, 1, Kind::Data),
                (8, 8, 0, Kind::Metadata),
                (9, 11, 1, Kind::Data)
            ]
        );
        assert_eq!((parts[1].last, parts[3].last), (6, 4));
    }

    #[test]
    fn excel_equal_extent_headers_and_summary() {
        let mut d = Detector::new(true);
        for (i, pattern) in ["T", "T..T...T", "T", ".TTT....T", ".TTTTTTTT"]
            .iter()
            .enumerate()
        {
            d.observe(i as u64 + 1, &shape(pattern));
        }
        for i in 6..=853 {
            d.observe(
                i,
                &shape(if i == 427 {
                    "NTNTTNNNN.."
                } else {
                    "NTTTTNNNN.."
                }),
            );
        }
        d.observe(856, &shape(".TTT.TTTT.."));
        for i in 857..=1260 {
            d.observe(i, &shape("NTTT.TNNN.."));
        }
        for i in 1262..=1263 {
            d.observe(i, &shape("...T....N.."));
        }
        let parts = d.finish();
        assert_eq!(
            ranges(&parts),
            [
                (1, 3, 0, Kind::Metadata),
                (4, 853, 2, Kind::Data),
                (856, 1260, 1, Kind::Data),
                (1262, 1263, 0, Kind::Metadata)
            ]
        );
        assert_eq!((parts[1].first, parts[1].last), (1, 9));
        assert_eq!((parts[2].first, parts[2].last), (1, 9));
        assert_eq!((parts[3].first, parts[3].last), (4, 9));
    }

    #[test]
    fn no_splitting_on_missing_values_or_late_columns() {
        let mut d = Detector::new(true);
        for (i, p) in [
            (1, "H"),
            (2, "N"),
            (3, "N"),
            (90, "..N"),
            (98, "N"),
            (122, "...T"),
        ] {
            d.observe(i, &shape(p));
        }
        let parts = d.finish();
        assert_eq!(ranges(&parts), [(1, 122, 1, Kind::Data)]);
        assert_eq!(parts[0].last, 4);
    }

    #[test]
    fn width_anomaly_and_headerless_continuation() {
        let mut d = Detector::new(false);
        for (i, pattern) in ["HHH", "NTT", "NTT", "NT", "NTT", "NTT"].iter().enumerate() {
            d.observe(i as u64 + 1, &shape(pattern));
        }
        assert_eq!(
            ranges(&d.finish()),
            [
                (1, 3, 1, Kind::Data),
                (4, 4, 0, Kind::Suspect),
                (5, 6, 0, Kind::Data)
            ]
        );
    }

    #[test]
    fn all_text_continuation_preserves_first_record_and_trailing_field() {
        let mut d = Detector::new(false);
        d.observe(1, &shape("HHH"));
        d.observe(2, &shape("TTT"));
        d.observe(3, &shape("TT"));
        d.observe(
            4,
            &[Some("a".into()), Some("b".into()), Some(String::new())],
        );
        d.observe(5, &shape("TTT"));
        assert_eq!(
            ranges(&d.finish()),
            [
                (1, 2, 1, Kind::Data),
                (3, 3, 0, Kind::Suspect),
                (4, 5, 0, Kind::Data)
            ]
        );
    }

    #[test]
    fn repeated_headings_create_separate_ranges() {
        for excel in [false, true] {
            let mut d = Detector::new(excel);
            for (i, p) in ["HHH", "NTT", "NTT", "HHH", "NNT", "NTT"]
                .iter()
                .enumerate()
            {
                d.observe(i as u64 + 1, &shape(p));
            }
            assert_eq!(
                ranges(&d.finish()),
                [(1, 3, 1, Kind::Data), (4, 6, 1, Kind::Data)]
            );
        }
    }

    #[test]
    fn quoted_newline_is_not_a_section_break() {
        let mut d = Detector::new(false);
        d.observe(1, &shape("HH"));
        d.observe(2, &[Some("a\r\nb".into()), Some("1".into())]);
        d.observe(4, &shape("TT"));
        d.observe(5, &shape("NT"));
        assert_eq!(ranges(&d.finish()), [(1, 5, 1, Kind::Data)]);
    }

    #[test]
    fn no_row_loss_for_extremely_irregular_text() {
        let mut d = Detector::new(false);
        for i in 1..=3000 {
            d.observe(i, &shape(if i % 2 == 1 { "NTT" } else { "T" }));
        }
        let parts = d.finish();
        assert!(parts.len() <= MAX_PARTS);
        assert!(
            parts
                .windows(2)
                .all(|pair| pair[0].end + 1 == pair[1].start)
        );
        assert_eq!(parts.first().unwrap().start, 1);
        let tail = parts.last().unwrap();
        assert_eq!((tail.end, tail.last, tail.kind), (3000, 3, Kind::Suspect));
    }
}
