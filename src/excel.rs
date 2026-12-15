//! Read only the selected OOXML worksheet. No formula evaluation or external links.
//! Keep numeric tokens as text, never route large identifiers through an f64.
use crate::{ImportOptions, Input};
use anyhow::{Context, Result, bail, ensure};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::ZipArchive;

const MAX_ROWS: u64 = 1_048_576;
const MAX_COLS: usize = 16_384;
const MAX_ROW_BYTES: usize = 32 << 20;
const MAX_CELL_BYTES: usize = 1 << 20;
const META_LIMIT: u64 = 16 << 20;
type Archive = ZipArchive<File>;
type Sink<'a> = dyn FnMut(Input) -> Result<()> + 'a;

/// Retain headers and preamble rows in the selected sheet. The headerless
/// reader preserves sparse columns, worksheet row numbers and late widening.
pub fn read_raw(path: &Path, options: &ImportOptions, emit: &mut Sink<'_>) -> Result<()> {
    let mut raw = options.clone();
    raw.header = None;
    read(path, &raw, emit)
}

pub fn read(path: &Path, options: &ImportOptions, emit: &mut Sink<'_>) -> Result<()> {
    let invalid_workbook = tr!(
        "XLSXを開けません。暗号化や破損を確認してください",
        "Could not open the XLSX file. Check whether it is encrypted or damaged.",
        "无法打开 XLSX 文件。请检查文件是否已加密或损坏。",
        "XLSX 파일을 열 수 없습니다. 파일이 암호화되었거나 손상되었는지 확인하세요."
    );
    let mut archive = ZipArchive::new(File::open(path)?).context(invalid_workbook)?;
    // Named reads alone do not check local headers against the central directory.
    archive
        .validate_header_consistency()
        .context(invalid_workbook)?;
    let mut parts = HashMap::new();
    let mut shared = None;
    {
        let mut rels = xml(&mut archive, "xl/_rels/workbook.xml.rels", META_LIMIT)?;
        loop {
            match rels.next()? {
                Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                    let ty = attr(&e, b"Type")?.unwrap_or_default();
                    if !ty.ends_with("/worksheet") && !ty.ends_with("/sharedStrings") {
                        continue;
                    }
                    ensure!(
                        attr(&e, b"TargetMode")?.as_deref() != Some("External"),
                        tr!(
                            "外部データは読み込めません",
                            "Cannot load external data.",
                            "无法读取外部数据。",
                            "외부 데이터를 불러올 수 없습니다."
                        )
                    );
                    let target = attr(&e, b"Target")?.context(tr!(
                        "XLSXの参照先がありません",
                        "Missing relationship target in the XLSX file.",
                        "XLSX 文件缺少引用目标。",
                        "XLSX 파일에 참조 대상이 없습니다."
                    ))?;
                    let part = if target.starts_with('/') {
                        target.trim_start_matches('/').to_owned()
                    } else {
                        format!("xl/{target}")
                    };
                    if ty.ends_with("/sharedStrings") {
                        shared = Some(part);
                    } else {
                        let id = attr(&e, b"Id")?.context(tr!(
                            "シート参照IDがありません",
                            "Missing sheet reference ID.",
                            "缺少工作表引用 ID。",
                            "시트 참조 ID가 없습니다."
                        ))?;
                        ensure!(
                            parts.insert(id, part).is_none(),
                            tr!(
                                "重複したシート参照IDです",
                                "Duplicate sheet reference ID.",
                                "工作表引用 ID 重复。",
                                "시트 참조 ID가 중복되었습니다."
                            )
                        );
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    let mut sheets = Vec::new();
    {
        let mut book = xml(&mut archive, "xl/workbook.xml", META_LIMIT)?;
        loop {
            match book.next()? {
                Event::Start(e) if e.local_name().as_ref() == b"sheet" => {
                    let name = attr(&e, b"name")?.context(tr!(
                        "シート名がありません",
                        "Missing sheet name.",
                        "缺少工作表名称。",
                        "시트 이름이 없습니다."
                    ))?;
                    let id = attr(&e, b"id")?.context(tr!(
                        "シートIDがありません",
                        "Missing sheet ID.",
                        "缺少工作表 ID。",
                        "시트 ID가 없습니다."
                    ))?;
                    if let Some(part) = parts.remove(&id) {
                        sheets.push((name, part));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    ensure!(
        !sheets.is_empty(),
        tr!(
            "読み取れるワークシートがありません",
            "No readable worksheets found.",
            "找不到可读取的工作表。",
            "읽을 수 있는 워크시트가 없습니다."
        )
    );
    emit(Input::Sheets(
        sheets.iter().map(|(name, _)| name.clone()).collect(),
    ))?;
    let (name, part) = sheets
        .iter()
        .find(|(n, _)| options.sheet.as_ref().is_none_or(|s| s == n))
        .context(tr!(
            "指定したシートがありません",
            "Could not find the selected sheet.",
            "找不到指定的工作表。",
            "지정한 시트를 찾을 수 없습니다."
        ))?;
    let mut strings = Shared::load(&mut archive, shared.as_deref())?;
    let mut sheet = xml(&mut archive, part, 16 << 30)?;
    let mut table = Table::new(name, options.header, emit);
    let mut in_data = false;
    let mut line = 0;
    loop {
        match sheet.next()? {
            Event::Start(e) if e.local_name().as_ref() == b"sheetData" => in_data = true,
            Event::End(e) if e.local_name().as_ref() == b"sheetData" => in_data = false,
            Event::Start(e) if in_data && e.local_name().as_ref() == b"row" => {
                let n = attr(&e, b"r")?
                    .map(|a| a.parse::<u64>())
                    .transpose()?
                    .unwrap_or(line + 1);
                ensure!(
                    n > line && n <= MAX_ROWS,
                    trf!(
                        "XLSXの行番号が不正です（{n}行）",
                        "Invalid XLSX row number ({n}).",
                        "XLSX 行号无效（第 {n} 行）。",
                        "XLSX 행 번호가 잘못되었습니다({n}행)."
                    )
                );
                line = n;
                let row = sheet.row(n, &mut strings).map_err(|e| {
                    anyhow::anyhow!(trf!(
                        "XLSXの{n}行目: {e}",
                        "XLSX row {n}: {e}",
                        "XLSX 第 {n} 行：{e}",
                        "XLSX {n}행: {e}"
                    ))
                })?;
                table.accept(line, row)?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    table.finish()
}

fn attr(e: &BytesStart<'_>, key: &[u8]) -> Result<Option<String>> {
    for a in e.attributes() {
        let a = a?;
        if a.key.local_name().as_ref() == key {
            return Ok(Some(
                quick_xml::escape::unescape(std::str::from_utf8(&a.value)?)?.into_owned(),
            ));
        }
    }
    Ok(None)
}

fn xml<'a>(zip: &'a mut Archive, path: &str, limit: u64) -> Result<Xml<impl BufRead + 'a>> {
    let part = zip.by_name(path).with_context(|| {
        trf!(
            "XLSX内の {path} を開けません",
            "Could not open {path} inside the XLSX file.",
            "无法打开 XLSX 文件中的 {path}。",
            "XLSX 파일에서 {path} 항목을 열 수 없습니다."
        )
    })?;
    ensure!(
        part.size() <= limit,
        tr!(
            "XLSX内部の展開サイズが上限を超えます",
            "Decompressed XLSX content exceeds the size limit.",
            "XLSX 文件解压后的大小超过上限。",
            "XLSX 파일의 압축 해제 크기가 제한을 초과합니다."
        )
    );
    let mut reader = Reader::from_reader(BufReader::new(part.take(limit + 1)));
    reader.config_mut().expand_empty_elements = true;
    Ok(Xml {
        reader,
        buf: Vec::new(),
        depth: 0,
    })
}

struct Xml<R> {
    reader: Reader<R>,
    buf: Vec<u8>,
    depth: usize,
}

impl<R: BufRead> Xml<R> {
    fn next(&mut self) -> Result<Event<'_>> {
        self.buf.clear();
        let event = self.reader.read_event_into(&mut self.buf)?;
        match &event {
            Event::Start(_) => {
                self.depth += 1;
                ensure!(
                    self.depth <= 128,
                    tr!(
                        "XLSXのXML階層が深すぎます",
                        "XML nesting is too deep in the XLSX file.",
                        "XLSX 文件中的 XML 嵌套层数过多。",
                        "XLSX 파일의 XML 중첩 수준이 너무 깊습니다."
                    )
                );
            }
            Event::End(_) => {
                self.depth = self.depth.checked_sub(1).context(tr!(
                    "XMLの終了位置が不正です",
                    "Unexpected XML closing tag.",
                    "XML 结束标记位置有误。",
                    "XML 닫는 태그 위치가 잘못되었습니다."
                ))?
            }
            Event::Eof => ensure!(
                self.depth == 0,
                tr!(
                    "XLSXのXMLが途中で終了しました",
                    "Unexpected end of XML in the XLSX file.",
                    "XLSX 文件中的 XML 意外结束。",
                    "XLSX 파일의 XML이 예기치 않게 끝났습니다."
                )
            ),
            Event::DocType(_) => bail!(tr!(
                "XLSXのDTDは未対応です",
                "DTDs in XLSX files are not supported.",
                "不支持 XLSX 文件中的 DTD。",
                "XLSX 파일의 DTD는 지원하지 않습니다."
            )),
            _ => {}
        }
        Ok(event)
    }

    // Read one <v>, <is> or <si>. Inline and shared rich text may contain
    // multiple runs. Phonetic guides are not part of the cell's value.
    fn value(&mut self, end: &[u8]) -> Result<String> {
        let mut text = String::new();
        let mut in_text = end == b"v";
        let mut phonetic = false;
        loop {
            match self.next()? {
                Event::Start(e) if e.local_name().as_ref() == b"rPh" => phonetic = true,
                Event::End(e) if e.local_name().as_ref() == b"rPh" => phonetic = false,
                Event::Start(e) if e.local_name().as_ref() == b"t" => in_text = !phonetic,
                Event::End(e) if e.local_name().as_ref() == b"t" => in_text = false,
                Event::Text(e) if in_text => text.push_str(&e.decode()?),
                Event::CData(e) if in_text => text.push_str(&e.decode()?),
                Event::GeneralRef(e) if in_text => {
                    let entity = format!("&{};", e.decode()?);
                    text.push_str(&quick_xml::escape::unescape(&entity)?);
                }
                Event::End(e) if e.local_name().as_ref() == end => return Ok(text),
                Event::Eof => bail!(tr!(
                    "セルが途中で終了しました",
                    "Unexpected end of cell.",
                    "单元格数据意外结束。",
                    "셀 데이터가 예기치 않게 끝났습니다."
                )),
                _ => {}
            }
            ensure!(
                text.len() <= MAX_CELL_BYTES,
                tr!(
                    "セルの展開サイズが1MiBを超えています",
                    "Decoded cell content exceeds 1 MiB.",
                    "单元格内容解码后超过 1 MiB。",
                    "디코딩한 셀의 크기가 1 MiB를 초과합니다."
                )
            );
        }
    }

    fn row(&mut self, line: u64, strings: &mut Shared) -> Result<Vec<Option<String>>> {
        let mut values = Vec::new();
        let mut bytes = 0;
        let mut last = 0;
        loop {
            match self.next()? {
                Event::Start(e) if e.local_name().as_ref() == b"c" => {
                    let col = match attr(&e, b"r")? {
                        Some(r) => column(&r, line)?,
                        None => last + 1,
                    };
                    ensure!(
                        col > last && col <= MAX_COLS,
                        tr!(
                            "列の位置が不正です",
                            "Invalid column position.",
                            "列位置无效。",
                            "열 위치가 잘못되었습니다."
                        )
                    );
                    last = col;
                    let ty = attr(&e, b"t")?.unwrap_or_default();
                    if let Some(s) = self.cell(&ty, strings).map_err(|e| {
                        anyhow::anyhow!(trf!(
                            "{col}列目: {e}",
                            "Column {col}: {e}",
                            "第 {col} 列：{e}",
                            "{col}열: {e}"
                        ))
                    })? {
                        bytes += s.len();
                        ensure!(
                            bytes <= MAX_ROW_BYTES,
                            tr!(
                                "行のサイズが32MiBを超えています",
                                "Row size exceeds 32 MiB.",
                                "行大小超过 32 MiB。",
                                "행 크기가 32 MiB를 초과합니다."
                            )
                        );
                        values.resize(col - 1, None);
                        values.push(Some(s));
                    }
                }
                Event::End(e) if e.local_name().as_ref() == b"row" => return Ok(values),
                Event::Eof => bail!(tr!(
                    "行が途中で終了しました",
                    "Unexpected end of row.",
                    "行数据意外结束。",
                    "행 데이터가 예기치 않게 끝났습니다."
                )),
                _ => {}
            }
        }
    }

    fn cell(&mut self, ty: &str, strings: &mut Shared) -> Result<Option<String>> {
        let mut formula = false;
        let mut value = None;
        loop {
            match self.next()? {
                Event::Start(e) if e.local_name().as_ref() == b"f" => formula = true,
                Event::Start(e) if e.local_name().as_ref() == b"v" => {
                    value = Some(self.value(b"v")?)
                }
                Event::Start(e) if e.local_name().as_ref() == b"is" => {
                    value = Some(self.value(b"is")?)
                }
                Event::End(e) if e.local_name().as_ref() == b"c" => break,
                Event::Eof => bail!(tr!(
                    "セルが途中で終了しました",
                    "Unexpected end of cell.",
                    "单元格数据意外结束。",
                    "셀 데이터가 예기치 않게 끝났습니다."
                )),
                _ => {}
            }
        }
        if formula && value.as_ref().is_none_or(|v| v.is_empty() && ty != "str") {
            bail!(tr!(
                "数式の保存結果がありません。再計算して保存したブックを開いてください",
                "No cached formula result. Recalculate and save the workbook, then reopen it.",
                "没有已保存的公式结果。请重新计算并保存工作簿，然后再打开。",
                "저장된 수식 결과가 없습니다. 통합 문서를 다시 계산하고 저장한 후 다시 여세요."
            ));
        }
        let Some(v) = value else { return Ok(None) };
        Ok(Some(match ty {
            "s" => strings.get(v.trim().parse()?)?,
            "inlineStr" | "str" => unescape_excel(v)?,
            "d" => v,
            "b" => match v.trim() {
                "1" | "true" => "TRUE".into(),
                "0" | "false" => "FALSE".into(),
                _ => bail!(tr!(
                    "真偽値が不正です",
                    "Invalid Boolean value.",
                    "布尔值无效。",
                    "논리값이 잘못되었습니다."
                )),
            },
            "e" => bail!(tr!(
                "Excelのエラー値が含まれています",
                "The cell contains an Excel error value.",
                "单元格包含 Excel 错误值。",
                "셀에 Excel 오류 값이 있습니다."
            )),
            "n" | "" if v.is_empty() => return Ok(None),
            "n" | "" => decimal(v)?,
            _ => bail!(tr!(
                "未対応のExcelセル形式です",
                "Unsupported Excel cell type.",
                "不支持此 Excel 单元格类型。",
                "지원하지 않는 Excel 셀 형식입니다."
            )),
        }))
    }
}

fn column(reference: &str, line: u64) -> Result<usize> {
    let mut col = 0;
    let mut pos = 0;
    for c in reference.bytes().take_while(u8::is_ascii_uppercase) {
        col = col * 26 + usize::from(c - b'A' + 1);
        ensure!(
            col <= MAX_COLS,
            tr!(
                "列番号が上限を超えています",
                "Column number exceeds the limit.",
                "列号超过上限。",
                "열 번호가 제한을 초과합니다."
            )
        );
        pos += 1;
    }
    ensure!(
        col > 0 && reference[pos..].parse::<u64>()? == line,
        tr!(
            "セル位置と行番号が一致しません",
            "Cell reference does not match the row number.",
            "单元格位置与行号不符。",
            "셀 위치와 행 번호가 일치하지 않습니다."
        )
    );
    Ok(col)
}

// Keep at most 16 MiB of the shared string bytes in memory. Each additional
// index entry costs eight bytes and points into an anonymous temporary file.
struct Shared {
    data: tempfile::SpooledTempFile,
    offsets: Vec<u64>,
}

impl Shared {
    fn load(zip: &mut Archive, part: Option<&str>) -> Result<Self> {
        let mut offsets = vec![0_u64];
        let mut data = tempfile::spooled_tempfile(16 << 20);
        if let Some(part) = part {
            let mut xml = xml(zip, part, 4 << 30)?;
            let mut writer = BufWriter::new(&mut data);
            loop {
                match xml.next()? {
                    Event::Start(e) if e.local_name().as_ref() == b"si" => {
                        ensure!(
                            offsets.len() <= 8_000_000,
                            tr!(
                                "共有文字列が800万件を超えています",
                                "The workbook contains more than 8 million shared strings.",
                                "共享字符串超过 800 万个。",
                                "공유 문자열이 800만 개를 초과합니다."
                            )
                        );
                        let s = unescape_excel(xml.value(b"si")?)?;
                        writer.write_all(s.as_bytes())?;
                        offsets.push(offsets.last().unwrap() + s.len() as u64);
                    }
                    Event::Eof => break,
                    _ => {}
                }
            }
            writer.flush()?;
        }
        Ok(Self { data, offsets })
    }

    fn get(&mut self, index: usize) -> Result<String> {
        let start = *self.offsets.get(index).context(tr!(
            "共有文字列が見つかりません",
            "Shared string not found.",
            "找不到共享字符串。",
            "공유 문자열을 찾을 수 없습니다."
        ))?;
        let end = *self.offsets.get(index + 1).context(tr!(
            "共有文字列の番号が不正です",
            "Invalid shared string index.",
            "共享字符串索引无效。",
            "공유 문자열 인덱스가 잘못되었습니다."
        ))?;
        let mut buf = vec![0; (end - start) as usize];
        self.data.seek(SeekFrom::Start(start))?;
        self.data.read_exact(&mut buf)?;
        Ok(String::from_utf8(buf)?)
    }
}

// OOXML escapes UTF-16 units. Decode only once so _x005F_x0041_ stays literal.
fn unescape_excel(s: String) -> Result<String> {
    if !s.contains("_x") {
        return Ok(s);
    }
    let mut units = Vec::new();
    let mut rest = s.as_str();
    while let Some((prefix, tail)) = rest.split_once("_x") {
        units.extend(prefix.encode_utf16());
        if let Some(hex) = tail.get(..4)
            && hex.as_bytes().iter().all(u8::is_ascii_hexdigit)
            && tail.as_bytes().get(4) == Some(&b'_')
        {
            units.push(u16::from_str_radix(hex, 16)?);
            rest = &tail[5..];
        } else {
            units.extend_from_slice(&[95, 120]);
            rest = tail;
        }
    }
    units.extend(rest.encode_utf16());
    Ok(String::from_utf16(&units)?)
}

fn decimal(value: String) -> Result<String> {
    let (mantissa, exp) = match value.split_once(['e', 'E']) {
        Some((m, e)) => (
            m,
            e.parse::<i32>().context(tr!(
                "数値の指数が不正です",
                "Invalid exponent in a number.",
                "数值的指数无效。",
                "숫자의 지수가 잘못되었습니다."
            ))?,
        ),
        None => (value.as_str(), 0),
    };
    let sign = if mantissa.starts_with('-') { "-" } else { "" };
    let digits = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    ensure!(
        (-1024..=1024).contains(&exp)
            && (1..=1024).contains(&(whole.len() + frac.len()))
            && whole
                .bytes()
                .chain(frac.bytes())
                .all(|b| b.is_ascii_digit()),
        tr!(
            "数値の保存形式が不正です",
            "Invalid stored number format.",
            "存储的数值格式无效。",
            "저장된 숫자 형식이 잘못되었습니다."
        )
    );
    if exp == 0 && value.len() == mantissa.len() && !whole.is_empty() && !digits.ends_with('.') {
        return Ok(value);
    }
    let point = whole.len() as i32 + exp;
    let d = format!("{whole}{frac}");
    if point <= 0 {
        Ok(format!("{sign}0.{}{d}", "0".repeat((-point) as usize)))
    } else if point as usize >= d.len() {
        Ok(format!("{sign}{d}{}", "0".repeat(point as usize - d.len())))
    } else {
        let (l, r) = d.split_at(point as usize);
        Ok(format!("{sign}{l}.{r}"))
    }
}

type Row = Vec<Option<String>>;

// Ignore declared dimensions and formatting-only cells. A bounded sample
// avoids frequent schema changes at startup, then Widen extends the schema
// before the first row with a value in a later column.
struct Table<'a, 'e> {
    emit: &'a mut Sink<'e>,
    name: &'a str,
    header: Option<usize>,
    names: Option<Row>,
    pending: Vec<(u64, Row)>,
    size: usize,
    width: usize,
}
impl<'a, 'e> Table<'a, 'e> {
    fn new(name: &'a str, header: Option<usize>, emit: &'a mut Sink<'e>) -> Self {
        Self {
            emit,
            name,
            header,
            names: None,
            pending: Vec::new(),
            size: 0,
            width: 0,
        }
    }

    fn accept(&mut self, line: u64, values: Row) -> Result<()> {
        if self.width > 0 {
            return self.send(line, values);
        }
        if let Some(n) = self.header {
            if line < n as u64 {
                return Ok(());
            }
            if line == n as u64 && !values.is_empty() {
                self.names = Some(values);
                return Ok(());
            }
            ensure!(
                self.names.is_some(),
                tr!(
                    "指定した見出し行に値がありません。見出し行を変更してください",
                    "The specified header row is empty. Choose a different row.",
                    "指定的表头行为空。请选择其他行。",
                    "지정한 머리글 행이 비어 있습니다. 다른 행을 선택하세요."
                )
            );
        }
        if !values.is_empty() {
            self.size += values.len() * std::mem::size_of::<Option<String>>()
                + values.iter().flatten().map(String::len).sum::<usize>();
            self.pending.push((line, values));
            if self.pending.len() >= 32 || self.size >= 4 << 20 {
                self.finish()?;
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        if self.width > 0 {
            return Ok(());
        }
        let mut names = self.names.take().unwrap_or_default();
        let width = self
            .pending
            .iter()
            .map(|(_, r)| r.len())
            .max()
            .unwrap_or(0)
            .max(names.len());
        ensure!(
            width > 0,
            tr!(
                "対象シートに読み取れる値がありません。見出し行を確認してください",
                "No readable values in this sheet. Check the header row.",
                "工作表中没有可读取的值。请检查表头行。",
                "시트에 읽을 수 있는 값이 없습니다. 머리글 행을 확인하세요."
            )
        );
        self.width = width;
        names.resize(width, None);
        let names = names
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                n.filter(|s| !s.is_empty())
                    .unwrap_or_else(|| trf!("列{}", "Column {}", "列{}", "열 {}", i + 1))
            })
            .collect();
        (self.emit)(Input::Header {
            names,
            format: trf!(
                "XLSX · {}（数式は保存結果）",
                "XLSX · {} (cached formula results)",
                "XLSX · {}（公式使用已保存的结果）",
                "XLSX · {} (저장된 수식 결과 사용)",
                self.name
            ),
        })?;
        for (line, row) in std::mem::take(&mut self.pending) {
            self.send(line, row)?;
        }
        Ok(())
    }

    fn send(&mut self, line: u64, mut values: Row) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        if values.len() > self.width {
            // The reader has already enforced MAX_COLS. Never revisit previous
            // rows or create a second header. The sink backfills them with NULL.
            (self.emit)(Input::Widen(values.len()))?;
            self.width = values.len();
        }
        values.resize(self.width, None);
        (self.emit)(Input::Row { line, values })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn workbook(rows: &str) -> Result<tempfile::NamedTempFile> {
        let mut file = tempfile::NamedTempFile::new()?;
        let mut zip = ZipWriter::new(file.as_file_mut());
        let sheet = format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
        for (part, xml) in [
            (
                "xl/workbook.xml",
                r#"<workbook xmlns:r="urn:rels"><sheets><sheet name="表1" r:id="r1"/><sheet name="表2" r:id="r2"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="r1" Target="worksheets/1.xml" Type="urn:rel/worksheet"/><Relationship Id="r2" Target="/xl/worksheets/2.xml" Type="urn:rel/worksheet"/><Relationship Id="r3" Target="sharedStrings.xml" Type="urn:rel/sharedStrings"/></Relationships>"#,
            ),
            (
                "xl/sharedStrings.xml",
                r#"<sst><si><r><t> A&amp;</t></r><r><t>日本語</t></r><rPh><t>よみ</t></rPh></si></sst>"#,
            ),
            ("xl/worksheets/1.xml", "<worksheet><sheetData/></worksheet>"),
            ("xl/worksheets/2.xml", sheet.as_str()),
        ] {
            zip.start_file(part, SimpleFileOptions::default())?;
            zip.write_all(xml.as_bytes())?;
        }
        zip.finish()?;
        Ok(file)
    }

    #[test]
    fn rejects_inconsistent_zip_headers_before_emitting_data() -> Result<()> {
        let file = workbook("<row r=\"1\"><c t=\"str\"><v>OK</v></c></row>")?;
        let mut bytes = std::fs::read(file.path())?;
        // Simulate a one-byte error in the first part name, leaving the index intact.
        let name = b"xl/workbook.xml";
        let offset = bytes.windows(name.len()).position(|s| s == name).unwrap();
        bytes[offset] = b'X';
        std::fs::write(file.path(), bytes)?;

        let error = read(file.path(), &ImportOptions::default(), &mut |_| {
            panic!("a damaged workbook must not emit data")
        })
        .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<zip::result::ZipError>(),
            Some(zip::result::ZipError::InvalidArchive(_))
        ));
        Ok(())
    }

    #[test]
    fn selected_sheet_sparse_rows_and_exact_tokens() -> Result<()> {
        let f = workbook(
            r#"
        <row r="2"><c r="A2" t="inlineStr"><is><t>名前</t></is></c><c r="C2" t="str"><v>数</v></c></row>
        <row r="3"><c r="XFD3" s="4"/></row>
        <row r="8"><c r="A8" t="s"><v>0</v></c><c r="C8"><f>1</f><v>12345678901234567890.05</v></c></row>
        <row r="10"><c r="B10" t="b"><v>0</v></c></row>"#,
        )?;
        let opts = ImportOptions {
            sheet: Some("表2".into()),
            header: Some(2),
            ..Default::default()
        };
        let mut events = Vec::new();
        read(f.path(), &opts, &mut |v| {
            events.push(v);
            Ok(())
        })?;
        assert_eq!(events.len(), 4);
        assert!(matches!(&events[0], Input::Sheets(s) if s == &["表1","表2"]));
        assert!(matches!(&events[1], Input::Header{names,..} if names == &["名前","列2","数"]));
        assert!(
            matches!(&events[2],Input::Row{line:8,values} if values==&[Some(" A&日本語".into()),None,Some("12345678901234567890.05".into())])
        );
        assert!(
            matches!(&events[3],Input::Row{line:10,values} if values==&[None,Some("FALSE".into()),None])
        );
        Ok(())
    }

    #[test]
    fn raw_preserves_preamble_headers_and_gaps() -> Result<()> {
        let f = workbook(
            r#"
            <row r="1"><c t="str"><v>Report</v></c></row>
            <row r="2"><c r="XFD2" s="4"/></row>
            <row r="5"><c r="B5" t="str"><v>Label</v></c></row>
            <row r="6"><c r="A6"><v>1</v></c><c r="C6"><v>2</v></c></row>
            <row r="9"><c r="A9" t="str"><v>Footer</v></c></row>"#,
        )?;
        let opts = ImportOptions {
            sheet: Some("表2".into()),
            header: Some(5),
            ..Default::default()
        };
        let mut events = Vec::new();
        read_raw(f.path(), &opts, &mut |v| {
            events.push(v);
            Ok(())
        })?;
        assert_eq!(events.len(), 6);
        assert!(matches!(&events[0],Input::Sheets(s) if s == &["表1","表2"]));
        assert!(matches!(&events[1],Input::Header{names,..} if names == &["列1","列2","列3"]));
        assert!(
            matches!(&events[2],Input::Row{line:1,values} if values[0].as_deref()==Some("Report"))
        );
        assert!(
            matches!(&events[3],Input::Row{line:5,values} if values==&[None,Some("Label".into()),None])
        );
        assert!(
            matches!(&events[4],Input::Row{line:6,values} if values==&[Some("1".into()),None,Some("2".into())])
        );
        assert!(
            matches!(&events[5],Input::Row{line:9,values} if values[0].as_deref()==Some("Footer"))
        );
        Ok(())
    }

    #[test]
    fn late_sparse_values_widen_once_per_new_extent() -> Result<()> {
        let mut rows = String::from(r#"<row r="1"><c t="str"><v>Name</v></c></row>"#);
        for line in 2..=40 {
            rows.push_str(&format!(r#"<row r="{line}"><c><v>1</v></c></row>"#));
        }
        rows.push_str(
            r#"
            <row r="100"><c r="XFD100" s="9"/></row>
            <row r="101"><c r="C101"><v>42</v></c></row>
            <row r="103"><c r="A103"><v>2</v></c></row>
            <row r="110"><c r="D110" t="str"><v>late</v></c></row>"#,
        );
        let f = workbook(&rows)?;
        let opts = ImportOptions {
            sheet: Some("表2".into()),
            header: Some(1),
            ..Default::default()
        };
        let mut headers = 0;
        let mut widths = Vec::new();
        let mut width = 0;
        let mut lines = Vec::new();
        read(f.path(), &opts, &mut |event| {
            match event {
                Input::Sheets(_) => {}
                Input::Header { names, .. } => {
                    headers += 1;
                    assert_eq!(names, ["Name"]);
                    width = names.len();
                }
                Input::Widen(n) => {
                    assert!(n > width);
                    width = n;
                    widths.push(n);
                }
                Input::Row { line, values } => {
                    lines.push(line);
                    assert_eq!(values.len(), width);
                    match line {
                        101 => assert_eq!(values, [None, None, Some("42".to_owned())]),
                        103 => assert_eq!(values, [Some("2".to_owned()), None, None]),
                        110 => assert_eq!(values, [None, None, None, Some("late".to_owned())]),
                        _ => assert_eq!(values, [Some("1".to_owned())]),
                    }
                }
            }
            Ok(())
        })?;
        assert_eq!(headers, 1);
        assert_eq!(widths, [3, 4]);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("sparse.xlsx");
        std::fs::copy(f.path(), &path)?;
        let w = crate::engine::Store::new()?.worker()?;
        let table = w.import(&path, &opts, |_| {})?;
        assert_eq!(table.names, ["Name", "列2", "列3", "列4"]);
        let page = w.page(&table, &crate::engine::View::new(4))?;
        assert_eq!(page.rows[0].1, [Some("1".into()), None, None, None]);
        assert_eq!(page.rows[39].1[2].as_deref(), Some("42"));
        assert_eq!(page.rows[41].1[3].as_deref(), Some("late"));
        assert_eq!(lines, (2..=40).chain([101, 103, 110]).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn failed_widen_does_not_emit_a_row_or_change_width() -> Result<()> {
        let mut emit = |event| match event {
            Input::Widen(3) => bail!("中止"),
            _ => panic!("unexpected event"),
        };
        let mut table = Table::new("表", None, &mut emit);
        table.width = 1;
        let err = table
            .send(100, vec![None, None, Some("3".into())])
            .unwrap_err();
        assert_eq!(err.to_string(), "中止");
        assert_eq!(table.width, 1);
        Ok(())
    }

    #[test]
    fn no_fake_value_for_uncached_formula() -> Result<()> {
        let f = workbook(r#"<row r="5"><c r="A5"><f>A1</f><v/></c></row>"#)?;
        let opts = ImportOptions {
            sheet: Some("表2".into()),
            header: None,
            ..Default::default()
        };
        let err = read(f.path(), &opts, &mut |_| Ok(()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("5行目") && err.contains("保存結果"));
        Ok(())
    }

    #[test]
    fn exact_decimal_and_escaped_text() -> Result<()> {
        assert_eq!(decimal("-1.23E-4".into())?, "-0.000123");
        assert_eq!(
            decimal("12345678901234567890E3".into())?,
            "12345678901234567890000"
        );
        assert_eq!(unescape_excel("_x000D__x005F_x0041_".into())?, "\r_x0041_");
        assert!(decimal("1e999999".into()).is_err());
        Ok(())
    }
}
