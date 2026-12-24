mod compare;
mod regions;
use crate::structure::{Detector, Kind, Part};
use crate::{ImportOptions, Input};
use anyhow::{Context, Result, bail, ensure};
pub use compare::Mapping;
use duckdb::{Connection, ToSql, params_from_iter};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc,
    },
};

// Running, cancellation accepted, or publication already committed.
#[derive(Debug, Default)]
pub struct Cancel(AtomicU8);
impl Cancel {
    pub fn request(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == 1
    }
    pub fn begin_commit(&self) -> bool {
        self.0
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}
pub type Row = (u64, Vec<Option<String>>);
pub struct Store {
    pub db: Connection,
    pub dir: Arc<tempfile::TempDir>,
    garbage: mpsc::Receiver<u64>,
    retired: mpsc::Sender<u64>,
}

static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Debug)]
struct Lease(u64, mpsc::Sender<u64>);
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.1.send(self.0);
    }
}

#[derive(Clone, Debug)]
struct NumericSummary {
    blanks: u64,
    total: String,
}

#[derive(Clone, Debug)]
pub struct Table {
    lease: Arc<Lease>,
    // The import owns the catalog until the GUI moves it to the file tab.
    // Child tables only share the physical table lease, never the catalog.
    pub catalog: Option<Box<Catalog>>,
    projection: Option<Arc<str>>,
    /// One-based source column of the first field. Derived tables start at 1.
    pub first_column: usize,
    pub names: Vec<String>,
    pub scales: Vec<usize>,
    // Present only for losslessly inferred numeric columns. Includes sparse XLSX cells.
    inferred: Vec<Option<NumericSummary>>,
    pub max_payload: usize,
    pub total: u64,
    pub format: String,
    pub sheets: Vec<String>,
    pub source: Vec<PathBuf>,
    pub original: Option<crate::bridge::Source>,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub tables: Vec<(Part, Table)>,
    pub active: usize,
}

impl Table {
    pub fn initial_view(&self) -> View {
        let mut view = View::new(self.names.len());
        for (column, inferred) in view.cols.iter_mut().zip(&self.inferred) {
            column.set_numeric(inferred.is_some());
        }
        view
    }

    // Cap the retained page before issuing the query, including empty wide cells.
    pub fn page_limit(&self) -> usize {
        let row_cost =
            (self.max_payload + self.names.len() * std::mem::size_of::<Option<String>>() + 64)
                .max(1);
        ((32 * 1024 * 1024) / row_cost).clamp(1, 5000)
    }
    pub fn id(&self) -> String {
        self.projection
            .as_deref()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("t{}", self.lease.0))
    }
    fn new(retired: mpsc::Sender<u64>) -> Self {
        Self {
            lease: Arc::new(Lease(NEXT.fetch_add(1, Ordering::Relaxed), retired)),
            catalog: None,
            projection: None,
            first_column: 1,
            names: vec![],
            scales: vec![],
            inferred: vec![],
            max_payload: 0,
            total: 0,
            format: String::new(),
            sheets: vec![],
            source: vec![],
            original: None,
        }
    }
}

impl Store {
    pub fn new() -> Result<Self> {
        let dir = Arc::new(tempfile::Builder::new().prefix("seere-").tempdir()?);
        let db = Connection::open(dir.path().join("session.duckdb"))?;
        db.execute_batch("SET threads=4; SET memory_limit='2GB'; SET max_temp_directory_size='32GB';
        SET autoinstall_known_extensions=false; SET autoload_known_extensions=false; SET enable_external_access=false;")?;
        let (retired, garbage) = mpsc::channel();
        Ok(Self {
            db,
            dir,
            garbage,
            retired,
        })
    }
    pub fn reader(&self) -> Result<Self> {
        // Only the owning thread releases unreferenced tables.
        Ok(Self {
            db: self.db.try_clone()?,
            dir: self.dir.clone(),
            retired: self.retired.clone(),
            garbage: mpsc::channel().1,
        })
    }
    pub fn worker(&self) -> Result<Worker> {
        Ok(Worker {
            db: self.db.try_clone()?,
            _dir: self.dir.clone(),
            retired: self.retired.clone(),
            cancel: Arc::new(Cancel::default()),
        })
    }
    pub fn clean(&self, worker: &Worker) -> Result<()> {
        for id in self.garbage.try_iter() {
            worker
                .db
                .execute_batch(&format!("DROP TABLE IF EXISTS t{id}"))?;
        }
        Ok(())
    }
}

pub struct Worker {
    pub db: Connection,
    _dir: Arc<tempfile::TempDir>,
    retired: mpsc::Sender<u64>,
    pub cancel: Arc<Cancel>,
}
pub enum Notice {
    Sheets(Vec<String>),
    Preview(Vec<String>, Vec<Row>, String),
    Progress(u64),
}
impl Worker {
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.is_cancelled(),
            tr!(
                "処理を中止しました",
                "Operation cancelled",
                "操作已取消",
                "작업을 취소했습니다"
            )
        );
        Ok(())
    }
    pub fn import(
        &self,
        path: &Path,
        opts: &ImportOptions,
        notify: impl FnMut(Notice),
    ) -> Result<Table> {
        self.read_table(path, opts, None, notify)
    }

    pub fn import_copy(&self, text: &str, opts: &ImportOptions) -> Result<Table> {
        self.read_table(Path::new(""), opts, Some(text), |_| {})
    }

    fn read_table(
        &self,
        path: &Path,
        opts: &ImportOptions,
        copy: Option<&str>,
        mut notify: impl FnMut(Notice),
    ) -> Result<Table> {
        let before = copy.is_none().then(|| fs::metadata(path)).transpose()?;
        let mut t = Table::new(self.retired.clone());
        if copy.is_none() {
            t.source.push(path.canonicalize()?);
        }
        let mut writer = None;
        let mut sample: Vec<Row> = vec![];
        let mut bytes = 0;
        let mut previewed = false;
        let mut profiles = vec![];
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        // Explicit header overrides retain the legacy single-table reader.
        let auto = !opts.strict && opts.header == Some(1);
        let excel = ext == "xlsx";
        let mut detector = auto.then(|| Detector::new(excel));
        let mut first_line = 0;
        let mut first_shapes = vec![];
        let mut last_line = 0;
        let mut emit = |input| {
            self.check()?;
            match input {
                Input::Sheets(s) => {
                    notify(Notice::Sheets(s.clone()));
                    t.sheets = s;
                }
                Input::Header { names, format } => {
                    ensure!(
                        writer.is_none() && !names.is_empty(),
                        tr!(
                            "見出しを読み取れません",
                            "Cannot read headers",
                            "无法读取表头",
                            "머리글을 읽을 수 없습니다"
                        )
                    );
                    let fields = (0..names.len())
                        .map(|i| format!("c{i} VARCHAR"))
                        .collect::<Vec<_>>()
                        .join(",");
                    self.db.execute_batch(&format!(
                        "CREATE TABLE {} (rid BIGINT, line BIGINT, {fields})",
                        t.id()
                    ))?;
                    writer = Some(self.db.appender(&t.id())?);
                    profiles.resize(names.len(), NumberProfile::default());
                    t.names = names;
                    t.format = format;
                }
                Input::Widen(width) => {
                    ensure!(
                        width > t.names.len() && width <= if excel { 16384 } else { 65536 },
                        tr!(
                            "シート列数が不正です",
                            "Invalid sheet column count",
                            "工作表列数无效",
                            "시트의 열 수가 잘못되었습니다"
                        )
                    );
                    writer
                        .take()
                        .context(tr!(
                            "見出しがありません",
                            "Missing headers",
                            "缺少表头",
                            "머리글이 없습니다"
                        ))?
                        .flush()?;
                    let added = (t.names.len()..width)
                        .map(|i| format!("c{i} VARCHAR"))
                        .collect::<Vec<_>>();
                    // Many new columns cost one schema change, even for a sparse worksheet.
                    let table = t.id();
                    let new_cols = (t.names.len()..width)
                        .map(|i| format!("NULL::VARCHAR AS c{i}"))
                        .collect::<Vec<_>>()
                        .join(",");
                    if added.len() == 1 {
                        self.db.execute_batch(&format!(
                            "ALTER TABLE {table} ADD COLUMN {}",
                            added[0]
                        ))?;
                    } else {
                        self.db.execute_batch(&format!(
                            "CREATE OR REPLACE TABLE {table} AS SELECT *,{new_cols} FROM {table}"
                        ))?;
                    }
                    bytes += sample.len()
                        * (width - t.names.len())
                        * std::mem::size_of::<Option<String>>();
                    if bytes > 4 * 1024 * 1024 {
                        sample.clear();
                    }
                    for (_, cells) in &mut sample {
                        cells.resize(width, None);
                    }
                    t.names.extend(
                        (t.names.len()..width)
                            .map(|i| trf!("列{}", "Column {}", "列{}", "열 {}", i + 1)),
                    );
                    profiles.resize(width, NumberProfile::default());
                    writer = Some(self.db.appender(&table)?);
                }
                Input::Row { line, mut values } => {
                    if let Some(d) = &mut detector {
                        if t.total == 0 {
                            first_line = line;
                            first_shapes = values
                                .iter()
                                .map(|s| s.as_deref().and_then(decimal_shape).unwrap_or_default())
                                .collect();
                        }
                        last_line = line;
                        d.observe(line, &values);
                        if values.len() < t.names.len() {
                            values.resize(t.names.len(), None);
                        }
                    }
                    if !previewed {
                        bytes += values.len() * std::mem::size_of::<Option<String>>();
                    }

                    ensure!(
                        values.len() == t.names.len(),
                        trf!(
                            "元行 {line} の列数が異なります",
                            "Unexpected column count in source row {line}",
                            "原始行 {line} 的列数不符",
                            "원본 {line}행의 열 수가 다릅니다"
                        )
                    );
                    t.max_payload = t
                        .max_payload
                        .max(values.iter().flatten().map(|x| x.len()).sum());
                    t.total += 1;
                    let rid = t.total as i64;
                    let src = line as i64;
                    let mut params: Vec<&dyn ToSql> = Vec::with_capacity(values.len() + 2);
                    params.push(&rid);
                    params.push(&src);
                    for (i, v) in values.iter().enumerate() {
                        params.push(v);
                        if let Some(s) = v {
                            // Reuse these profiles for the common single-header case.
                            if !auto || rid > 1 {
                                profiles[i].observe(s);
                            }
                            if !previewed {
                                bytes += s.len();
                            }
                        }
                    }
                    writer
                        .as_mut()
                        .context(tr!(
                            "見出しがありません",
                            "Missing headers",
                            "缺少表头",
                            "머리글이 없습니다"
                        ))?
                        .append_row(&params[..])?;
                    if !previewed {
                        if bytes <= 4 * 1024 * 1024 {
                            sample.push((line, values));
                        }
                        if sample.len() == 200 || bytes >= 4 * 1024 * 1024 {
                            notify(Notice::Preview(
                                t.names.clone(),
                                std::mem::take(&mut sample),
                                t.format.clone(),
                            ));
                            previewed = true;
                        }
                    }
                    if t.total.is_multiple_of(10_000) {
                        notify(Notice::Progress(t.total));
                    }
                }
            }
            Ok(())
        };
        let mut original = None;
        match ext.as_str() {
            _ if copy.is_some() => crate::delimited::read_copy(copy.unwrap(), opts, &mut emit),
            "xlsx" if auto => crate::excel::read_raw(path, opts, &mut emit),
            "csv" | "tsv" | "txt" if auto => {
                crate::delimited::read_raw(path, opts, &mut emit).map(|s| original = Some(s))
            }
            "xlsx" => crate::excel::read(path, opts, &mut emit),
            "csv" | "tsv" | "txt" => {
                crate::delimited::read(path, opts, &mut emit).map(|s| original = Some(s))
            }
            _ => bail!(tr!(
                "CSV・TSV・TXT（区切りテキスト）・XLSXファイルを選択してください",
                "Choose a CSV, TSV, delimited TXT or XLSX file",
                "请选择 CSV、TSV、分隔文本 TXT 或 XLSX 文件",
                "CSV, TSV, 구분 기호가 있는 TXT 또는 XLSX 파일을 선택하세요"
            )),
        }?;
        writer
            .context(tr!(
                "空のファイルです",
                "The file is empty",
                "文件为空",
                "빈 파일입니다"
            ))?
            .flush()?;
        self.check()?;
        if let Some(before) = before {
            let after = fs::metadata(path)?;
            ensure!(
                before.len() == after.len()
                    && before.modified()? == after.modified()?
                    && path.canonicalize()? == t.source[0],
                tr!(
                    "読み込み中にファイルが変更されました。開き直してください",
                    "The file changed while loading. Open it again.",
                    "加载时文件已更改。请重新打开。",
                    "불러오는 중에 파일이 변경되었습니다. 다시 열어 주세요."
                )
            );
            if let Some(mut source) = original {
                source.path.clone_from(&t.source[0]);
                t.original = Some(source);
            }
        }
        if let Some(d) = detector {
            ensure!(
                t.total > 0,
                tr!(
                    "データがありません",
                    "No data available",
                    "没有数据",
                    "데이터가 없습니다"
                )
            );
            // All includes the first record as well as any subsequent headings.
            first_shapes.resize(profiles.len(), (0, 0));
            t.scales = profiles
                .iter()
                .zip(first_shapes)
                .map(|(p, (whole, scale))| {
                    let scale = scale.max(p.scale);
                    if whole.max(p.whole) + scale <= 38 {
                        scale
                    } else {
                        39
                    }
                })
                .collect();
            return self.partition(t, d.finish(), first_line, last_line, profiles);
        }
        t.apply_profiles(profiles);
        Ok(t)
    }
}
impl Table {
    fn apply_profiles(&mut self, profiles: Vec<NumberProfile>) {
        let t = self;
        for profile in profiles {
            let fits = profile.whole + profile.scale <= 38;
            t.scales.push(if fits { profile.scale } else { 39 });
            let numeric = fits && !profile.keep_text && profile.numbers > 0;
            t.inferred.push(numeric.then(|| NumericSummary {
                blanks: t.total - profile.numbers,
                total: profile.total.display(profile.scale),
            }));
        }
    }
}

// Observe every row during the existing precision check. A late text value or
// zero-padded code rules out automatic conversion, even after a numeric preview.
#[derive(Clone, Default)]
struct NumberProfile {
    whole: usize,
    scale: usize,
    numbers: u64,
    total: DecimalSum,
    keep_text: bool,
}
impl NumberProfile {
    fn observe(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some((whole, scale)) = decimal_shape(s) {
            // Keep precision information even when the user must opt in.
            let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
            self.keep_text |= matches!(unsigned.as_bytes(), [b'0', b'0'..=b'9', ..]);
            let old_scale = self.scale;
            self.whole = self.whole.max(whole);
            self.scale = self.scale.max(scale);
            self.numbers += 1;
            if !self.keep_text && self.whole + self.scale <= 38 {
                self.total
                    .add(unsigned, s.starts_with('-'), old_scale, scale);
            }
        } else {
            self.keep_text = true;
        }
    }
}

// Values have already passed decimal_shape. Keep a signed scaled integer,
// aligning only when the number of fractional digits changes. Never use f64.
#[derive(Clone, Default)]
struct DecimalSum {
    units: i128,
    wide: Option<num_bigint::BigInt>,
}
fn overflow_label() -> &'static str {
    tr!("桁数超過", "Overflow", "位数超限", "자릿수 초과")
}

#[derive(Clone, Copy, PartialEq)]
enum Aggregate {
    Sum,
    Distinct,
    Blank,
    Invalid,
}

impl Aggregate {
    fn label(self) -> &'static str {
        match self {
            Self::Sum => tr!("合計", "Sum", "合计", "합계"),
            Self::Distinct => tr!("種類", "Distinct", "唯一值数", "고유값 수"),
            Self::Blank => Op::Empty.label(),
            Self::Invalid => Op::Invalid.label(),
        }
    }
}

fn sum_overflow(error: &duckdb::Error) -> bool {
    error.to_string().contains("Overflow in HUGEINT addition")
}

impl DecimalSum {
    fn add(&mut self, unsigned: &str, negative: bool, old_scale: usize, scale: usize) {
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        // Up to 38 significant digits, including the aligned fractional part.
        let mut units = 0i128;
        for digit in whole.bytes().chain(fraction[..scale].bytes()) {
            units = units * 10 + i128::from(digit - b'0');
        }
        if negative {
            units = -units;
        }
        if scale < old_scale {
            units *= 10i128.pow((old_scale - scale) as u32);
        }
        self.add_units(units, 10i128.pow(scale.saturating_sub(old_scale) as u32));
    }

    // Widen only when needed. Large positive and negative values can cancel
    // even if a partial total does not fit into the usual accumulator.
    fn add_units(&mut self, units: i128, factor: i128) {
        if let Some(wide) = &mut self.wide {
            if factor != 1 {
                *wide *= factor;
            }
            *wide += units;
        } else if let Some(sum) = self
            .units
            .checked_mul(factor)
            .and_then(|x| x.checked_add(units))
        {
            self.units = sum;
        } else {
            self.wide = Some(num_bigint::BigInt::from(self.units) * factor + units);
        }
    }

    fn display(&self, scale: usize) -> String {
        let units = match &self.wide {
            None => self.units,
            Some(big) => match i128::try_from(big) {
                Ok(value) => value,
                Err(_) => return overflow_label().into(),
            },
        };
        if units.unsigned_abs() >= 10u128.pow(38) {
            return overflow_label().into();
        }
        if scale == 0 {
            return units.to_string();
        }
        let mut value = format!("{:0width$}", units.unsigned_abs(), width = scale + 1);
        value.insert(value.len() - scale, '.');
        if units < 0 {
            value.insert(0, '-');
        }
        value
    }
}

/// Summary lines end in a decimal or a status message. Keep the original
/// digits and scale, regardless of the language or a partial-result prefix.
pub fn summary_number(line: &str) -> Option<&str> {
    let (_, value) = line.rsplit_once(' ')?;
    decimal_shape(value).map(|_| value)
}

fn decimal_shape(text: &str) -> Option<(usize, usize)> {
    let s = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (a, b) = match s.split_once('.') {
        Some((a, b)) if !b.is_empty() => (a, b),
        Some(_) => return None,
        None => (s, ""),
    };
    if a.is_empty() || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((
        a.trim_start_matches('0').len(),
        b.trim_end_matches('0').len(),
    ))
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Op {
    #[default]
    Contains,
    Equal,
    NotEqual,
    Prefix,
    Suffix,
    Less,
    Greater,
    AtLeast,
    AtMost,
    Empty,
    Filled,
    Invalid,
}
impl Op {
    pub fn label(self) -> &'static str {
        match self {
            Self::Contains => tr!("含む", "Contains", "包含", "포함"),
            Self::Equal => tr!("一致", "Equals", "等于", "같음"),
            Self::NotEqual => tr!("不一致", "Does not equal", "不等于", "같지 않음"),
            Self::Prefix => tr!("前方一致", "Starts with", "开头是", "시작 문자"),
            Self::Suffix => tr!("後方一致", "Ends with", "结尾是", "끝 문자"),
            Self::Less => tr!("未満", "Less than", "小于", "미만"),
            Self::Greater => tr!("より大きい", "Greater than", "大于", "초과"),
            Self::AtLeast => tr!("以上", "At least", "大于等于", "이상"),
            Self::AtMost => tr!("以下", "At most", "小于等于", "이하"),
            Self::Empty => tr!("空欄", "Blank", "空白", "빈칸"),
            Self::Filled => tr!("空欄以外", "Not blank", "非空白", "빈칸 아님"),
            Self::Invalid => tr!("変換失敗", "Invalid", "转换失败", "변환 실패"),
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Column {
    pub numeric: bool,
    pub filters: Vec<(Op, String)>,
    pub sum: bool,
    pub unique: bool,
}
impl Column {
    // Only called for new columns and explicit type changes, never on refresh.
    pub fn set_numeric(&mut self, numeric: bool) {
        self.numeric = numeric;
        self.sum = numeric;
        self.filters.clear();
    }
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub pinned: Vec<(usize, bool, String)>,
    pub cols: Vec<Column>,
    pub order: Vec<(usize, bool)>,
    pub page: usize,
    pub size: usize,
}
impl View {
    pub fn new(width: usize) -> Self {
        Self {
            cols: vec![Column::default(); width],
            size: 1000,
            ..Self::default()
        }
    }
    pub fn filtered(&self) -> bool {
        !self.pinned.is_empty() || self.cols.iter().any(|c| !c.filters.is_empty())
    }
}
#[derive(Default)]
pub struct Page {
    pub rows: Vec<Row>,
    pub count: u64,
    pub summary: Vec<String>,
}
fn expr(t: &Table, i: usize, numeric: bool) -> Result<String> {
    ensure!(
        i < t.scales.len(),
        tr!(
            "列を選択してください",
            "Select a column",
            "请选择列",
            "열을 선택하세요"
        )
    );
    if !numeric {
        return Ok(format!("nullif(c{i}, '')"));
    }
    let scale = t.scales[i];
    ensure!(
        scale <= 38,
        trf!(
            "列 {} は38桁の精度に収まりません。文字列のまま確認してください",
            "Column {} exceeds 38 digits of precision. Keep it as text.",
            "第 {} 列超出 38 位精度。请按文本查看。",
            "{}열은 38자리 정밀도를 초과합니다. 텍스트로 확인하세요.",
            i + 1
        )
    );
    Ok(format!(
        "CASE WHEN regexp_full_match(c{i}, '[+-]?[0-9]+([.][0-9]+)?') THEN TRY_CAST(c{i} AS DECIMAL(38,{scale})) END"
    ))
}
fn conditions(t: &Table, v: &View) -> Result<(String, Vec<String>)> {
    ensure!(
        t.names.len() == v.cols.len(),
        tr!(
            "列数が変更されました",
            "The column count has changed",
            "列数已更改",
            "열 수가 변경되었습니다"
        )
    );
    let mut params = vec![];
    let mut terms = vec![];
    for (i, numeric, s) in &v.pinned {
        let x = expr(t, *i, *numeric)?;
        let val = if *numeric {
            let (_, scale) = decimal_shape(s).context(tr!(
                "比較キーの型を確認してください",
                "Check the comparison key type",
                "请检查比较键的类型",
                "비교 키의 형식을 확인하세요"
            ))?;
            ensure!(
                scale <= 38,
                tr!(
                    "比較キーが長すぎます",
                    "The comparison key is too long",
                    "比较键过长",
                    "비교 키가 너무 깁니다"
                )
            );
            format!("CAST(? AS DECIMAL(38,{scale}))")
        } else {
            "?".to_owned()
        };
        terms.push(format!("({x})={val}"));
        params.push(s.clone());
    }
    for (i, c) in v.cols.iter().enumerate() {
        if !c.filters.is_empty() {
            terms.push(column_condition(t, i, c, &mut params)?);
        }
    }
    Ok((
        if terms.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", terms.join(" AND "))
        },
        params,
    ))
}

fn column_condition(t: &Table, i: usize, c: &Column, params: &mut Vec<String>) -> Result<String> {
    let x = expr(t, i, c.numeric)?;
    let mut alternatives = Vec::with_capacity(c.filters.len());
    for (op, s) in &c.filters {
        alternatives.push(match op {
            Op::Empty => format!("nullif(c{i},'') IS NULL"),
            Op::Filled => format!("nullif(c{i},'') IS NOT NULL"),
            Op::Invalid => format!("nullif(c{i},'') IS NOT NULL AND ({x}) IS NULL"),
            Op::Contains | Op::Prefix | Op::Suffix => {
                ensure!(
                    !c.numeric,
                    tr!(
                        "数字には一致または大小条件を使ってください",
                        "Use equality or range filters for numbers",
                        "请对数字使用相等或大小比较条件",
                        "숫자에는 일치 또는 크기 비교 조건을 사용하세요"
                    )
                );
                params.push(s.clone());
                let f = match op {
                    Op::Contains => "contains",
                    Op::Prefix => "starts_with",
                    _ => "ends_with",
                };
                format!("{f}({x}, ?)")
            }
            _ => {
                let cmp = match op {
                    Op::Equal => "=",
                    Op::NotEqual => "<>",
                    Op::Less => "<",
                    Op::Greater => ">",
                    Op::AtLeast => ">=",
                    _ => "<=",
                };
                let value = if c.numeric {
                    let (w, scale) = decimal_shape(s).context(tr!(
                        "数字の条件を確認してください",
                        "Check the numeric filter",
                        "请检查数字筛选条件",
                        "숫자 필터 조건을 확인하세요"
                    ))?;
                    ensure!(
                        w + scale <= 38,
                        tr!(
                            "条件の数値が38桁を超えています",
                            "The filter value exceeds 38 digits",
                            "筛选值超过 38 位",
                            "필터 값이 38자리를 초과합니다"
                        )
                    );
                    format!("CAST(? AS DECIMAL(38,{scale}))")
                } else {
                    "?".into()
                };
                params.push(s.clone());
                format!("({x}) {cmp} {value}")
            }
        });
    }
    Ok(format!("({})", alternatives.join(" OR ")))
}

fn order(t: &Table, v: &View) -> Result<String> {
    let mut parts = vec![];
    for &(i, desc) in &v.order {
        let x = expr(t, i, v.cols[i].numeric)?;
        parts.push(format!(
            "({x}) {} NULLS LAST",
            if desc { "DESC" } else { "ASC" }
        ));
        parts.push(format!("(nullif(c{i},'') IS NOT NULL) ASC"));
    }
    parts.push("rid ASC".into());
    Ok(format!(" ORDER BY {}", parts.join(",")))
}

impl Worker {
    // DuckDB SUM(DECIMAL) uses i128 internally. On overflow only, stream the
    // same filtered decimal values in bounded batches and widen partial sums.
    fn wide_totals(
        &self,
        t: &Table,
        filter: &str,
        params: &[String],
        sums: &[(usize, usize)],
        output: &mut [Option<String>],
    ) -> Result<()> {
        use duckdb::arrow::array::Decimal128Array;
        let fields = sums
            .iter()
            .map(|&(_, i)| expr(t, i, true))
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            !fields.is_empty(),
            tr!(
                "集計対象がありません",
                "No columns to summarize",
                "没有可汇总的列",
                "집계할 열이 없습니다"
            )
        );
        let sql = format!("SELECT {} FROM {}{filter}", fields.join(","), t.id());
        let mut stmt = self.db.prepare(&sql)?;
        let mut totals = vec![None; sums.len()];
        for batch in stmt.stream_arrow(params_from_iter(params))? {
            self.check()?;
            let batch = batch?;
            for (column, total) in batch.columns().iter().zip(&mut totals) {
                let numbers = column
                    .as_any()
                    .downcast_ref::<Decimal128Array>()
                    .context(tr!(
                        "合計の再計算には十進数の列が必要です",
                        "Recalculating the sum requires a decimal column",
                        "重新计算合计需要十进制数值列",
                        "합계를 다시 계산하려면 십진수 열이 필요합니다"
                    ))?;
                for units in numbers.iter().flatten() {
                    total
                        .get_or_insert_with(DecimalSum::default)
                        .add_units(units, 1);
                }
            }
        }
        for (&(j, i), total) in sums.iter().zip(totals) {
            output[j] = total.map(|sum| sum.display(t.scales[i]));
        }
        Ok(())
    }

    // Rank by the very same predicate and stable sort as page(). Source
    // record starts stay physical line numbers even inside a projection.
    pub fn row_in_view(&self, t: &Table, v: &View, line: u64) -> Result<Option<u64>> {
        if !v.filtered() && v.order.is_empty() {
            return self.position(t, line).map(Some);
        }
        let (filter, params) = conditions(t, v)?;
        let sql = format!(
            "SELECT min(pos) FROM (SELECT line, row_number() OVER ({}) - 1 AS pos FROM {}{filter}) WHERE line = {line}",
            order(t, v)?,
            t.id()
        );
        Ok(self
            .db
            .query_row(&sql, params_from_iter(&params), |row| row.get(0))?)
    }

    pub fn page(&self, t: &Table, v: &View) -> Result<Page> {
        self.check()?;
        let (filter, params) = conditions(t, v)?;
        let mut aggs = vec!["count(*)".to_string()];
        let mut labels = vec![];
        let mut summary = vec![String::new(); t.names.len()];
        let filtered = v.filtered();
        for (i, c) in v.cols.iter().enumerate() {
            if !c.numeric && !c.unique && !c.sum {
                continue;
            }
            // Inferred columns were validated during import. Opening a wide file
            // must not trigger an aggregate query over every numeric column.
            let inferred = t.inferred.get(i).and_then(Option::as_ref);
            let cached = inferred.filter(|_| c.numeric && !filtered);
            if let Some(data) = cached {
                if c.sum {
                    summary[i] = format!("{} {}", Aggregate::Sum.label(), data.total);
                }
                if !c.unique {
                    if data.blanks > 0 {
                        if c.sum {
                            summary[i].push('\n');
                        }
                        summary[i].push_str(&format!(
                            "{} {}",
                            Aggregate::Blank.label(),
                            data.blanks
                        ));
                    }
                    continue;
                }
            }
            if !c.sum && !c.unique && inferred.is_some_and(|data| data.blanks == 0) {
                continue;
            }
            let x = expr(t, i, c.numeric)?;
            if c.sum && cached.is_none() {
                ensure!(
                    c.numeric,
                    tr!(
                        "合計には「数字とする」を指定してください",
                        "Select “Treat as number” to calculate a sum",
                        "请选中“视为数字”以计算合计",
                        "합계를 계산하려면 ‘숫자로 처리’를 선택하세요"
                    )
                );
                aggs.push(format!("cast(sum({x}) as varchar)"));
                labels.push((i, Aggregate::Sum));
            }
            if c.unique {
                aggs.push(format!("cast(count(distinct {x}) as varchar)"));
                labels.push((i, Aggregate::Distinct));
            }
            aggs.push(format!(
                "cast(count(*) filter (where nullif(c{i},'') is null) as varchar)"
            ));
            labels.push((i, Aggregate::Blank));
            if c.numeric && inferred.is_none() {
                aggs.push(format!("cast(count(*) filter (where nullif(c{i},'') is not null and ({x}) is null) as varchar)"));
                labels.push((i, Aggregate::Invalid));
            }
        }
        let mut count = t.total;
        if filtered || !labels.is_empty() {
            let run = |columns: &[String]| {
                let sql = format!("SELECT {} FROM {}{filter}", columns.join(","), t.id());
                self.db.query_row(&sql, params_from_iter(&params), |row| {
                    let values = (1..columns.len())
                        .map(|j| row.get::<_, Option<String>>(j))
                        .collect::<duckdb::Result<Vec<_>>>()?;
                    Ok((row.get::<_, u64>(0)?, values))
                })
            };
            // Keep all summaries in one scan. Only isolate columns if an extreme
            // sum exceeds the database accumulator, so the rest of the grid survives.
            let (matched, values) = match run(&aggs) {
                Err(e) if sum_overflow(&e) => {
                    let mut sums = vec![];
                    for (j, &(i, metric)) in labels.iter().enumerate() {
                        if metric == Aggregate::Sum {
                            sums.push((j, i));
                            aggs[j + 1] = "NULL::VARCHAR".into();
                        }
                    }
                    let (count, mut values) = run(&aggs)?;
                    self.wide_totals(t, &filter, &params, &sums, &mut values)?;
                    (count, values)
                }
                other => other?,
            };
            count = matched;
            for ((i, metric), value) in labels.into_iter().zip(values) {
                let mut value = value.unwrap_or_else(|| "—".into());
                if metric == Aggregate::Sum
                    && decimal_shape(&value).is_some_and(|(whole, _)| whole + t.scales[i] > 38)
                {
                    value = overflow_label().into();
                }
                if matches!(metric, Aggregate::Invalid | Aggregate::Blank) && value == "0" {
                    continue;
                }
                let s = &mut summary[i];
                if metric == Aggregate::Invalid && !s.is_empty() {
                    s.insert_str(0, tr!("参考値 ", "Partial ", "参考值 ", "참고값 "));
                }
                if !s.is_empty() {
                    s.push('\n');
                }
                s.push_str(&format!("{} {value}", metric.label()));
            }
        }
        self.check()?;
        let offset = v.page * v.size;
        let sql = if !v.filtered() && v.order.is_empty() {
            format!(
                "select * from {} where rid between {} and {} order by rid",
                t.id(),
                offset + 1,
                offset + v.size
            )
        } else {
            format!(
                "select * from {}{filter}{} limit {} offset {offset}",
                t.id(),
                order(t, v)?,
                v.size
            )
        };
        let mut stmt = self.db.prepare(&sql)?;
        let mut result = stmt.query(params_from_iter(&params))?;
        let mut rows = vec![];
        while let Some(row) = result.next()? {
            let cells = (0..v.cols.len())
                .map(|i| row.get::<_, Option<String>>(i + 2))
                .collect::<duckdb::Result<Vec<_>>>()?;
            rows.push((row.get(1)?, cells));
        }
        Ok(Page {
            rows,
            count,
            summary,
        })
    }

    pub fn distinct(&self, t: &Table, v: &View, i: usize) -> Result<Table> {
        let (filter, params) = conditions(t, v)?;
        let val = expr(t, i, v.cols[i].numeric)?;
        let mut d = Table::new(self.retired.clone());
        d.names = vec![
            t.names[i].clone(),
            tr!("出現件数", "Occurrences", "出现次数", "출현 횟수").into(),
        ];
        d.scales = vec![t.scales[i], 0];
        d.source = t.source.clone();
        d.max_payload = t.max_payload + 64;
        d.format = tr!("ユニーク値", "Distinct values", "唯一值", "고유값").into();
        let sql = format!(
            "CREATE TABLE {} AS SELECT n AS rid, n AS line, val::VARCHAR AS c0, freq::VARCHAR AS c1
     FROM (SELECT row_number() OVER(ORDER BY val) AS n, val, count(*) AS freq
        FROM (SELECT {val} AS val FROM {}{filter}) WHERE val IS NOT NULL GROUP BY val)",
            d.id(),
            t.id()
        );
        self.db.execute(&sql, params_from_iter(&params))?;
        d.total = self
            .db
            .query_row(&format!("SELECT count(*) FROM {}", d.id()), [], |row| {
                row.get(0)
            })?;
        Ok(d)
    }

    pub fn save(
        &self,
        t: &Table,
        v: &View,
        expected: u64,
        dst: &mut crate::export::Destination,
        bom: bool,
        header: bool,
    ) -> Result<u64> {
        use duckdb::arrow::array::{Array, LargeStringArray, StringArray, StringViewArray};
        let (filter, params) = conditions(t, v)?;
        let sep = if dst
            .path()
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tsv"))
        {
            b'\t'
        } else {
            b','
        };
        let sql = format!(
            "SELECT * EXCLUDE (rid,line) FROM {}{filter}{}",
            t.id(),
            order(t, v)?
        );
        crate::export::write(dst, &t.source, &t.names, sep, bom, header, |out| {
            let mut n = 0;
            let mut stmt = self.db.prepare(&sql)?;
            for batch in stmt.stream_arrow(params_from_iter(params))? {
                let batch = batch?;
                for r in 0..batch.num_rows() {
                    self.check()?;
                    let mut row = Vec::with_capacity(t.names.len());
                    for a in batch.columns() {
                        row.push(if a.is_null(r) {
                            None
                        } else if let Some(col) = a.as_any().downcast_ref::<StringArray>() {
                            Some(col.value(r).to_owned())
                        } else if let Some(col) = a.as_any().downcast_ref::<LargeStringArray>() {
                            Some(col.value(r).to_owned())
                        } else if let Some(col) = a.as_any().downcast_ref::<StringViewArray>() {
                            Some(col.value(r).to_owned())
                        } else {
                            bail!(tr!(
                                "出力できない列型です",
                                "Cannot export this column type",
                                "无法导出此列类型",
                                "이 열 형식은 내보낼 수 없습니다"
                            ))
                        });
                    }
                    out(&row)?;
                    n += 1;
                }
            }
            ensure!(
                n == expected,
                tr!(
                    "出力件数が一致しません",
                    "The exported row count differs from the expected count",
                    "导出行数与预期不符",
                    "내보낸 행 수가 예상과 다릅니다"
                )
            );
            self.check()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn infer_numbers_without_losing_text_or_running_a_second_parse() -> Result<()> {
        let store = Store::new()?;
        let worker = store.worker()?;
        let path = store.dir.path().join("example.csv");
        fs::write(
            &path,
            concat!(
                "code,whole,decimal,empty,mixed,space,zero,padded,wide,signed\n",
                "00123,10,0.25,,1, ,0,+01,123456789012345678901234567890123456789,+2\n",
                "123,2,-1.25,,x,2,0.0,-00.5,0,3\n",
                "7,0,,,3,,0.10,1,1,-1\n"
            ),
        )?;
        let t = worker.import(&path, &ImportOptions::default(), |_| {})?;
        let mut view = t.initial_view();
        let flags: Vec<_> = view.cols.iter().map(|c| c.numeric).collect();
        assert_eq!(
            flags,
            [
                false, true, true, false, false, false, true, false, false, true
            ]
        );
        let page = worker.page(&t, &view)?;
        assert_eq!(page.summary[2], "合計 -1.00\n空欄 1");
        assert_eq!(page.summary[1], "合計 12");
        assert_eq!(page.summary[6], "合計 0.1");
        assert_eq!(page.summary[9], "合計 4");
        assert!(page.summary[0].is_empty());
        assert_eq!(page.rows[0].1[0].as_deref(), Some("00123"));
        assert_eq!(page.rows[0].1[9].as_deref(), Some("+2"));
        view.cols[1].filters = vec![(Op::Greater, "1".into())];
        view.order.push((1, false));
        view.cols[2].sum = true;
        let filtered = worker.page(&t, &view)?;
        assert_eq!(filtered.summary[2], "合計 -1.00");
        assert_eq!(filtered.rows[0].1[1].as_deref(), Some("2"));
        view.cols[0].numeric = true;
        assert_eq!(worker.distinct(&t, &view, 0)?.total, 1);
        view.cols[0].numeric = false;
        assert_eq!(worker.distinct(&t, &view, 0)?.total, 2);
        view.cols[1].set_numeric(false);
        assert!(view.cols[1].filters.is_empty());
        assert_eq!(worker.page(&t, &view)?.rows[1].1[1].as_deref(), Some("10"));
        Ok(())
    }

    #[test]
    fn or_within_columns_preserves_other_filters_and_detail_keys() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        let path = store.dir.path().join("filters.csv");
        fs::write(
            &path,
            "code,n\nAA,-1\nAB,0\nB,10\nC,11\nAA,\nB,bad\nC,bad\n",
        )?;
        let t = w.import(&path, &ImportOptions::default(), |_| {})?;
        let mut v = t.initial_view();
        v.cols[0].filters = vec![
            (Op::Prefix, "A".into()),
            (Op::Equal, "B".into()),
            (Op::Equal, "AA".into()), // matches the first row again
        ];
        v.cols[1].set_numeric(true);
        v.cols[1].filters = vec![(Op::Less, "0".into()), (Op::AtLeast, "10".into())];
        v.size = 1;
        let first = w.page(&t, &v)?;
        assert_eq!(first.count, 2);
        assert_eq!(first.rows[0].0, 2);
        assert_eq!(first.summary[1], "合計 9");
        v.page = 1;
        assert_eq!(w.page(&t, &v)?.rows[0].0, 4);
        assert_eq!(w.distinct(&t, &v, 0)?.total, 2);

        v.page = 0;
        v.cols[1].filters = vec![(Op::Empty, String::new()), (Op::Invalid, String::new())];
        let missing = w.page(&t, &v)?;
        assert_eq!(missing.count, 2);
        assert_eq!(missing.rows[0].0, 6);
        v.pinned.push((0, false, "B".into()));
        let detail = w.page(&t, &v)?;
        assert_eq!(detail.count, 1);
        assert_eq!(detail.rows[0].0, 7);

        v.cols[1].filters.push((Op::Equal, "bad".into()));
        let err = conditions(&t, &v).unwrap_err();
        assert!(err.to_string().contains("数字の条件"));
        Ok(())
    }

    #[test]
    fn default_sums_follow_scope_and_respect_opt_out() -> Result<()> {
        let store = Store::new()?;
        let worker = store.worker()?;
        let path = store.dir.path().join("sum.csv");
        fs::write(
            &path,
            "key,amount,rate,code\nA,5,0.5,001\nA,-5.2700,0.10,002\nB,+0.1,,003\n",
        )?;
        let t = worker.import(&path, &ImportOptions::default(), |_| {})?;
        let mut v = t.initial_view();
        v.size = 1;
        v.page = 2;
        let original = worker.page(&t, &v)?;
        assert_eq!(original.summary, ["", "合計 -0.17", "合計 0.6\n空欄 1", ""]);
        v.page = 0;
        v.cols[0].filters = vec![(Op::Filled, String::new())];
        assert_eq!(worker.page(&t, &v)?.summary, original.summary);
        v.cols[0].filters = vec![(Op::Equal, "A".into())];
        v.cols[1].sum = false;
        v.cols[3].set_numeric(true);
        v.order.push((1, true));
        let subset = worker.page(&t, &v)?;
        assert_eq!(subset.summary, ["", "", "合計 0.6", "合計 3"]);
        v.cols[0].filters = vec![(Op::Equal, "C".into())];
        assert_eq!(worker.page(&t, &v)?.summary[2], "合計 —");
        v.cols[0].filters.clear();
        v.cols[3].set_numeric(false);
        assert_eq!(
            worker.page(&t, &v)?.summary,
            ["", "", "合計 0.6\n空欄 1", ""]
        );
        Ok(())
    }

    #[test]
    fn overflowing_default_total_does_not_hide_rows_or_other_totals() -> Result<()> {
        let store = Store::new()?;
        let worker = store.worker()?;
        let path = store.dir.path().join("big.csv");
        let large = "9".repeat(38);
        fs::write(&path, format!("key,big,small\nA,{large},3\nA,{large},5\n"))?;
        let table = worker.import(&path, &ImportOptions::default(), |_| {})?;
        let mut v = table.initial_view();
        let page = worker.page(&table, &v)?;
        assert_eq!(page.summary, ["", "合計 桁数超過", "合計 8"]);
        v.cols[0].filters = vec![(Op::Equal, "A".into())];
        let page = worker.page(&table, &v)?;
        assert_eq!(page.summary, ["", "合計 桁数超過", "合計 8"]);
        assert_eq!(page.count, 2);
        Ok(())
    }

    #[test]
    fn exact_totals_survive_large_partial_sums() -> Result<()> {
        let store = Store::new()?;
        let worker = store.worker()?;
        let path = store.dir.path().join("cancellation.csv");
        let n = format!("9{}", "0".repeat(36));
        fs::write(
            &path,
            format!("key,a,b,c\nA,{n},{n}.1,3\nA,{n},{n},4\nA,-{n},-{n},\nA,0.1,0,\n"),
        )?;
        let t = worker.import(&path, &ImportOptions::default(), |_| {})?;
        let mut view = t.initial_view();
        let page = worker.page(&t, &view)?;
        assert_eq!(page.summary[1], format!("合計 {n}.1"));
        assert_eq!(page.summary[2], page.summary[1]);
        view.cols[0].filters = vec![(Op::Equal, "A".into())];
        let filtered = worker.page(&t, &view)?;
        assert_eq!(filtered.summary, page.summary);
        Ok(())
    }

    #[test]
    fn late_mixed_values_override_numeric_preview() -> Result<()> {
        let store = Store::new()?;
        let path = store.dir.path().join("late.tsv");
        let mut text = String::from("a\tb\tc\td\n");
        text.push_str(&"2\t3\t4\t5\n".repeat(205));
        text.push_str("002\tx\t\t6\n");
        fs::write(&path, text)?;
        let mut preview = false;
        let table = store
            .worker()?
            .import(&path, &ImportOptions::default(), |event| {
                if let Notice::Preview(_, rows, _) = event {
                    assert_eq!(rows.len(), 200);
                    preview = true;
                }
            })?;
        assert!(preview);
        let view = table.initial_view();
        assert_eq!(
            view.cols.iter().map(|c| c.numeric).collect::<Vec<_>>(),
            [false, false, true, true]
        );
        Ok(())
    }

    #[test]
    fn txt_infers_delimiters_and_respects_manual_choice() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        for sep in [',', '|', ';', '\t'] {
            let path = store.dir.path().join("table.txt");
            fs::write(&path, format!("id{sep}value\n001{sep}a\n"))?;
            let table = w.import(&path, &ImportOptions::default(), |_| {})?;
            assert_eq!(table.names, ["id", "value"]);
            let opts = ImportOptions {
                delimiter: Some(':'),
                ..Default::default()
            };
            let single = w.import(&path, &opts, |_| {})?;
            assert_eq!(single.names.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn full_flow() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        let path = store.dir.path().join("原本.csv");
        fs::write(
            &path,
            "key,key,\n00123,0.1,a\n123,0.2,b\n00001,,a\n00002,NG,c\n",
        )?;
        let t = w.import(&path, &ImportOptions::default(), |_| {})?;
        let mut v = View::new(3);
        v.cols[1].numeric = true;
        v.cols[1].sum = true;
        v.cols[0].unique = true;
        let p = w.page(&t, &v)?;
        assert_eq!(p.count, 4);
        assert!(p.summary[1].contains("合計 0.3"), "{:?}", p.summary);
        assert!(p.summary[1].contains("変換失敗 1"));
        assert!(p.summary[0].contains("種類 4"));
        v.cols[0].numeric = true;
        assert_eq!(w.distinct(&t, &v, 0)?.total, 3);
        v.cols[0].filters = vec![(Op::Equal, "123".into())];
        v.size = 1;
        assert_eq!(w.page(&t, &v)?.count, 2);
        v.page = 1;
        assert_eq!(w.page(&t, &v)?.rows[0].0, 3);
        let output = store.dir.path().join("出力.tsv");
        assert_eq!(
            w.save(
                &t,
                &v,
                2,
                &mut crate::export::Destination::capture(&output)?,
                false,
                true
            )?,
            2
        );
        assert_eq!(
            fs::read_to_string(output)?,
            "key\tkey\t\r\n00123\t0.1\ta\r\n123\t0.2\tb\r\n"
        );
        v.cols[0].filters.clear();
        v.cols[2].filters = vec![(Op::Contains, "' OR 1=1 --".into())];
        assert_eq!(w.page(&t, &v)?.count, 0);
        Ok(())
    }
    #[test]
    fn derived_decimal_fidelity() -> Result<()> {
        let store = Store::new()?;
        let worker = store.worker()?;
        let path = store.dir.path().join("values.csv");
        fs::write(&path, "ID,n\n1.2,1\n1.3,1\n")?;
        let t = worker.import(&path, &ImportOptions::default(), |_| {})?;
        let view = View::new(2);
        let list = worker.distinct(&t, &view, 0)?;
        let comparison = worker.compare(
            &t,
            &view,
            &t,
            &view,
            &[Mapping::default()],
            &[Mapping {
                left: 1,
                right: 1,
                ..Default::default()
            }],
        )?;
        for data in [list, comparison] {
            let mut v = View::new(data.names.len());
            v.cols[0].numeric = true;
            v.cols[0].unique = true;
            v.cols[0].sum = true;
            let result = worker.page(&data, &v)?;
            assert!(result.summary[0].contains("種類 2"));
            assert!(result.summary[0].contains("合計 2.5"));
        }
        Ok(())
    }
    #[test]
    fn preview_and_cancel() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        let file = store.dir.path().join("test.tsv");
        fs::write(&file, format!("a\tb\n{}", "1\t2\n".repeat(501)))?;
        let mut seen = false;
        let r = w.import(&file, &ImportOptions::default(), |msg| {
            if let Notice::Preview(_, r, _) = msg {
                assert_eq!(r.len(), 200);
                seen = true;
                w.cancel.request();
            }
        });
        assert!(seen && r.is_err());
        store.clean(&w)?;
        Ok(())
    }
}

#[cfg(test)]
mod volume {
    use super::*;
    #[test]
    #[ignore = "requires generated files from tools/million.py"]
    fn million_rows() -> Result<()> {
        let db = Store::new()?;
        let worker = db.worker()?;
        for ext in ["csv", "xlsx"] {
            let path = PathBuf::from(format!(".local-tools/million.{ext}"));
            let now = std::time::Instant::now();
            let t = worker.import(&path, &ImportOptions::default(), |n| {
                if let Notice::Preview(_, data, _) = n {
                    eprintln!("{ext} preview {:?} rows={}", now.elapsed(), data.len());
                }
            })?;
            eprintln!("{ext} imported in {:?}", now.elapsed());
            assert_eq!(t.total, 1_000_000);
            let mut view = t.initial_view();
            assert!(!view.cols[0].numeric && view.cols[1].numeric && view.cols[2].numeric);
            view.page = 999;
            let page = worker.page(&t, &view)?;
            assert_eq!(page.rows.last().unwrap().1[0].as_deref(), Some("01000000"));
            view.page = 0;
            assert_eq!(page.summary[1], "合計 100000.0");
            assert_eq!(page.summary[2], "合計 4500000");
            view.cols[2].unique = true;
            let page = worker.page(&t, &view)?;
            assert_eq!(page.summary[1], "合計 100000.0");
            assert_eq!(page.summary[2], "合計 4500000\n種類 10");
            view.cols[2].filters = vec![(Op::Equal, "7".into())];
            let filtered = worker.page(&t, &view)?;
            assert_eq!(filtered.count, 100000);
            assert_eq!(filtered.summary[1], "合計 10000.0");
            view.cols[2].filters.push((Op::Equal, "8".into()));
            let combined = worker.page(&t, &view)?;
            assert_eq!(combined.count, 200000);
            assert_eq!(combined.summary[1], "合計 20000.0");
            assert_eq!(combined.summary[2], "合計 1500000\n種類 2");
            eprintln!("{ext} checked {:?}", now.elapsed());
        }
        Ok(())
    }
}
