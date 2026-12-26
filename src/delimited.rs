//! Bounded delimited text reader shared by strict and multi-table import.
use crate::{ImportOptions, Input, bridge::Source};
use anyhow::{Context, Result, bail, ensure};
use encoding_rs::{DecoderResult, Encoding, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE};
use std::{fs::File, io::Read, path::Path};

const CHUNK: usize = 64 * 1024;
const MAX_RECORD: usize = 64 * 1024 * 1024; // decoded bytes, including delimiters
const MAX_COLUMNS: usize = 65_536;

fn charset(sample: &[u8], requested: &str) -> Result<(&'static Encoding, usize)> {
    let explicit = match requested.trim().to_ascii_lowercase().as_str() {
        "" | "auto" | "自動" | "自動判定" => None,
        "utf-8" | "utf8" | "utf-8 bom" => Some(UTF_8),
        "cp932" | "shift_jis" | "shift-jis" | "sjis" | "windows-31j" => Some(SHIFT_JIS),
        "euc-jp" => Some(encoding_rs::EUC_JP),
        "utf-16le" | "utf16le" => Some(UTF_16LE),
        "utf-16be" | "utf16be" => Some(UTF_16BE),
        _ => bail!(tr!(
            "対応していない文字コードです。",
            "Unsupported encoding.",
            "不支持此字符编码。",
            "지원하지 않는 인코딩입니다."
        )),
    };
    if let Some((encoding, skip)) = Encoding::for_bom(sample) {
        ensure!(
            explicit.is_none_or(|e| e == encoding),
            tr!(
                "指定した文字コードとBOMが一致しません。",
                "The selected encoding does not match the byte order mark (BOM).",
                "所选编码与字节顺序标记 (BOM) 不符。",
                "선택한 인코딩과 바이트 순서 표시(BOM)가 일치하지 않습니다."
            )
        );
        return Ok((encoding, skip));
    }
    if let Some(encoding) = explicit {
        return Ok((encoding, 0));
    }

    // ASCII punctuation in BOM-less UTF-16 has a zero byte on a consistent side.
    let mut zero = [0_usize; 2];
    for pair in sample.as_chunks::<2>().0 {
        for i in 0..2 {
            if pair[i] == 0 && pair[1 - i].is_ascii() && pair[1 - i] != 0 {
                zero[i] += 1;
            }
        }
    }
    let enc = if zero[1] >= 2 && zero[1] > zero[0] * 4 {
        UTF_16LE
    } else if zero[0] >= 2 && zero[0] > zero[1] * 4 {
        UTF_16BE
    } else if std::str::from_utf8(sample).is_err_and(|e| e.error_len().is_some()) {
        SHIFT_JIS
    } else {
        UTF_8
    };
    if enc == UTF_8
        && !sample.is_ascii()
        && std::str::from_utf8(sample).is_ok()
        && SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(sample)
            .is_some()
    {
        bail!(tr!(
            "UTF-8 と CP932 の両方で読み取れます。読込設定で文字コードを指定してください。",
            "Both UTF-8 and CP932 are possible. Choose an encoding in Import settings.",
            "文件可按 UTF-8 或 CP932 读取。请在“导入设置”中指定编码。",
            "UTF-8과 CP932 모두로 읽을 수 있습니다. 가져오기 설정에서 인코딩을 선택하세요."
        ));
    }
    Ok((enc, 0))
}

// Count separators outside quotes. With no fixed header, leading titles and
// metadata may differ from the main table. Score the most common nonzero
// separator count in a bounded sample, then use coverage and extension.
fn infer_delimiter(sample: &str, fallback: char, header: Option<usize>) -> char {
    const SAMPLE_ROWS: usize = 64;
    let mut best = (0, 0, false, 0);
    let mut delimiter = fallback;
    const CANDIDATES: [char; 4] = [',', '\t', ';', '|'];
    for candidate in CANDIDATES {
        let mut counts = Vec::with_capacity(SAMPLE_ROWS);
        let (mut quoted, mut populated, mut count) = (false, false, 0);
        let mut field_start = true;
        let mut chars = sample.chars().peekable();
        while let Some(ch) = chars.next() {
            if !quoted && matches!(ch, '\r' | '\n') {
                field_start = true;
                if populated {
                    counts.push(count);
                    if counts.len() == SAMPLE_ROWS {
                        break;
                    }
                    populated = false;
                    count = 0;
                }
            } else {
                populated = true;
                if quoted {
                    if ch == '"' && chars.next_if_eq(&'"').is_none() {
                        quoted = false;
                    }
                } else {
                    quoted = field_start && ch == '"';
                    // Until the delimiter is known, protect quoted content
                    // after any possible separator from competing candidates.
                    field_start = CANDIDATES.contains(&ch);
                    if ch == candidate {
                        count += 1;
                    }
                }
            }
        }
        if populated && !quoted && counts.len() < SAMPLE_ROWS {
            counts.push(count);
        }
        let start = header.unwrap_or(1).saturating_sub(1);
        let body = counts.get_mut(start..).unwrap_or_default();
        let width = if header.is_some() {
            body.first().copied().unwrap_or(0)
        } else {
            body.sort_unstable();
            body.chunk_by(|a, b| a == b)
                .filter(|group| group[0] > 0)
                .max_by_key(|group| group.len())
                .map_or(0, |group| group[0])
        };
        if width > 0 {
            // A common thousands separator can be more regular than the
            // real delimiter across blocks. Give coverage equal weight.
            let consistent = body.iter().filter(|&&n| n == width).count();
            let coverage = body.iter().filter(|&&n| n > 0).count();
            let score = (
                consistent + coverage,
                coverage,
                candidate == fallback,
                width,
            );
            if score > best {
                best = score;
                delimiter = candidate;
            }
        }
    }
    delimiter
}

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Bare,
    Quoted,
    AfterQuote,
}

struct Records<'a> {
    emit: &'a mut dyn FnMut(Input) -> Result<()>,
    header: Option<usize>,
    raw: bool,
    format: String,
    delimiter: char,
    width: Option<usize>,
    preserve_blank: bool,
    header_line: Option<usize>,
    record: usize,
    line: u64,
    start: u64,
    bytes: usize,
    prev_cr: bool,
    state: State,
    fields: Vec<Option<String>>,
    value: String,
}

impl Records<'_> {
    fn field(&mut self) -> Result<()> {
        ensure!(
            self.fields.len() < MAX_COLUMNS,
            trf!(
                "{}行目の列数が上限（{}列）を超えました。",
                "Line {} exceeds the limit of {} columns.",
                "第 {} 行的列数超过了 {} 列的上限。",
                "{}행의 열 수가 최대 허용치인 {}개를 초과했습니다.",
                self.start,
                MAX_COLUMNS
            )
        );
        self.fields.push(Some(std::mem::take(&mut self.value)));
        self.state = State::Bare;
        Ok(())
    }

    fn finish_record(&mut self) -> Result<()> {
        ensure!(
            self.state != State::Quoted,
            trf!(
                "{}行目から始まる引用符が閉じていません。",
                "Unclosed quotation mark starting on line {}.",
                "第 {} 行起的引号未闭合。",
                "{}행에서 시작한 따옴표가 닫히지 않았습니다.",
                self.start
            )
        );
        if self.bytes == 0 {
            return Ok(());
        }
        self.field()?;
        self.bytes = 0;
        self.record += 1;
        let values = std::mem::take(&mut self.fields);
        if self.header.is_some_and(|n| self.record < n) {
            return Ok(());
        }
        if let Some(width) = self.width {
            if self.raw {
                // Widen the backing store before emitting the row. Keep each
                // record at its actual width for structure detection.
                if values.len() > width {
                    (self.emit)(Input::Widen(values.len()))?;
                    self.width = Some(values.len());
                }
            } else {
                ensure!(
                    values.len() == width,
                    trf!(
                        "{}行目の列数が一致しません（想定 {} 列、実際 {} 列）。",
                        "Column count mismatch on line {} (expected {}, found {}).",
                        "第 {} 行的列数不符，应为 {} 列，实际为 {} 列。",
                        "{}행의 열 수가 일치하지 않습니다(예상 {}개, 실제 {}개).",
                        self.start,
                        width,
                        values.len()
                    )
                );
            }
        } else {
            self.width = Some(values.len());
            let format = std::mem::take(&mut self.format);
            if self.header.is_some() {
                self.header_line = Some(self.start as usize);
                let names = values.into_iter().map(Option::unwrap_or_default).collect();
                return (self.emit)(Input::Header { names, format });
            }
            let names = (1..=values.len())
                .map(|i| trf!("列{i}", "Column {i}", "列{i}", "열 {i}"))
                .collect();
            (self.emit)(Input::Header { names, format })?;
        }
        (self.emit)(Input::Row {
            line: self.start,
            values,
        })
    }

    fn feed(&mut self, text: &str) -> Result<()> {
        for ch in text.chars() {
            let paired_lf = self.prev_cr && ch == '\n';
            self.prev_cr = ch == '\r';
            if matches!(ch, '\r' | '\n') {
                if !paired_lf {
                    self.line += 1;
                }
                if self.state != State::Quoted {
                    // An empty record in a one-column transfer is an empty
                    // cell. The second half of CRLF never starts a new row.
                    if self.preserve_blank && !paired_lf && self.bytes == 0 {
                        self.bytes = 1;
                    }
                    self.finish_record()?;
                    self.start = self.line;
                    continue;
                }
            }
            self.bytes += ch.len_utf8();
            ensure!(
                self.bytes <= MAX_RECORD,
                trf!(
                    "{}行目のレコードが上限（64 MiB）を超えました。",
                    "The record on line {} exceeds 64 MiB.",
                    "第 {} 行的记录超过了 64 MiB 的上限。",
                    "{}행의 레코드가 64 MiB를 초과했습니다.",
                    self.start
                )
            );
            match self.state {
                State::Quoted if ch == '"' => self.state = State::AfterQuote,
                State::Quoted => self.value.push(ch),
                _ if ch == self.delimiter => self.field()?,
                State::AfterQuote if ch == '"' => {
                    self.value.push('"');
                    self.state = State::Quoted;
                }
                // Some TSV writers emit a literal quoted phrase followed by
                // more text. Restore both quotes only if no field/row boundary
                // was consumed and no doubled quotes were decoded.
                State::AfterQuote
                    if self.delimiter == '\t' && !self.value.contains(['\t', '\r', '\n', '"']) =>
                {
                    self.value.insert(0, '"');
                    self.value.push('"');
                    self.value.push(ch);
                    self.state = State::Bare;
                }
                State::AfterQuote => {
                    bail!(trf!(
                        "{}行目の閉じ引用符の後に余分な文字があります。",
                        "Extra characters after the closing quotation mark on line {}.",
                        "第 {} 行的结束引号后有多余字符。",
                        "{}행의 닫는 따옴표 뒤에 불필요한 문자가 있습니다.",
                        self.line
                    ))
                }
                State::Bare if ch == '"' && self.value.is_empty() => self.state = State::Quoted,
                State::Bare => self.value.push(ch),
            }
        }
        Ok(())
    }
}

pub fn read(
    path: &Path,
    options: &ImportOptions,
    emit: &mut dyn FnMut(Input) -> Result<()>,
) -> Result<Source> {
    read_impl(path, options, emit, false, None)
}

/// Keep every nonblank logical record, including headers and trailers.
pub fn read_raw(
    path: &Path,
    options: &ImportOptions,
    emit: &mut dyn FnMut(Input) -> Result<()>,
) -> Result<Source> {
    read_impl(path, options, emit, true, None)
}

pub fn read_copy(
    text: &str,
    options: &ImportOptions,
    emit: &mut dyn FnMut(Input) -> Result<()>,
) -> Result<()> {
    read_impl(Path::new(""), options, emit, false, Some(text)).map(|_| ())
}

fn read_impl(
    path: &Path,
    options: &ImportOptions,
    emit: &mut dyn FnMut(Input) -> Result<()>,
    raw: bool,
    copy: Option<&str>,
) -> Result<Source> {
    let header = if raw { None } else { options.header };
    ensure!(
        header != Some(0),
        tr!(
            "見出し行は1以上で指定してください。",
            "The header row number must be at least 1.",
            "表头行号必须大于或等于 1。",
            "머리글 행 번호는 1 이상이어야 합니다."
        )
    );
    ensure!(
        !matches!(options.delimiter, Some('"' | '\r' | '\n')),
        tr!(
            "区切り文字に引用符や改行は使えません。",
            "A quotation mark or line break cannot be used as a delimiter.",
            "不能使用引号或换行符作为分隔符。",
            "따옴표나 줄 바꿈은 구분 기호로 사용할 수 없습니다."
        )
    );
    let mut file: Box<dyn Read + '_> = match copy {
        Some(text) => Box::new(text.as_bytes()),
        None => Box::new(File::open(path).context(tr!(
            "ファイルを開けません。",
            "Could not open the file.",
            "无法打开文件。",
            "파일을 열 수 없습니다."
        ))?),
    };
    let mut bytes = vec![0; CHUNK];
    let mut n = file.read(&mut bytes).context(tr!(
        "先頭の読み込みに失敗しました。",
        "Could not read the start of the file.",
        "无法读取文件开头。",
        "파일의 시작 부분을 읽을 수 없습니다."
    ))?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    digest.update(&bytes[..n]);
    // A leading U+FEFF in a text transfer is data, not a byte order mark.
    let (encoding, mut pos) = if copy.is_some() {
        (UTF_8, 0)
    } else {
        charset(&bytes[..n], &options.encoding)?
    };
    let bom = pos > 0;
    let name = if encoding == SHIFT_JIS {
        "CP932"
    } else {
        encoding.name()
    };
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut text = String::with_capacity(CHUNK * 3 + 16);
    let fallback = if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("txt"))
    {
        '\t'
    } else {
        ','
    };
    let mut parser = Records {
        emit,
        header,
        raw,
        format: String::new(),
        delimiter: fallback,
        width: None,
        preserve_blank: copy.is_some(),
        header_line: None,
        record: 0,
        line: 1,
        start: 1,
        bytes: 0,
        prev_cr: false,
        state: State::Bare,
        fields: Vec::new(),
        value: String::new(),
    };
    let mut offset = 0_u64;
    loop {
        text.clear();
        let (result, used) =
            decoder.decode_to_string_without_replacement(&bytes[pos..n], &mut text, n == 0);
        pos += used;
        if offset == 0 && parser.record == 0 && parser.format.is_empty() {
            parser.delimiter = options
                .delimiter
                .unwrap_or_else(|| infer_delimiter(&text, fallback, header));
            let sep = match parser.delimiter {
                '\t' => tr!("タブ", "Tab", "制表符", "탭").to_string(),
                c => c.to_string(),
            };
            parser.format = trf!(
                "{name} · 区切り {sep}",
                "{name} · Delimiter {sep}",
                "{name} · 分隔符 {sep}",
                "{name} · 구분 기호 {sep}"
            );
        }
        parser.feed(&text)?;
        match result {
            DecoderResult::Malformed(length, after) => {
                let byte =
                    (offset + pos as u64).saturating_sub(u64::from(length) + u64::from(after)) + 1;
                bail!(trf!(
                    "{}行目（{}バイト目）に不正なデータがあります。文字コードを確認してください。",
                    "Invalid data on line {} (byte {}). Check the encoding.",
                    "第 {} 行（第 {} 字节）的数据无效。请检查编码。",
                    "{}행({}번째 바이트)에 잘못된 데이터가 있습니다. 인코딩을 확인하세요.",
                    parser.line,
                    byte
                ));
            }
            DecoderResult::OutputFull => continue,
            DecoderResult::InputEmpty if n == 0 => break,
            DecoderResult::InputEmpty => {
                offset += n as u64;
                pos = 0;
                n = file.read(&mut bytes).context(tr!(
                    "ファイルの読み込みに失敗しました。",
                    "Could not read the file.",
                    "无法读取文件。",
                    "파일을 읽을 수 없습니다."
                ))?;
                digest.update(&bytes[..n]);
            }
        }
    }
    parser.finish_record()?;
    ensure!(
        parser.record > 0,
        tr!(
            "ファイルにデータがありません。",
            "The file contains no data.",
            "文件中没有数据。",
            "파일에 데이터가 없습니다."
        )
    );
    ensure!(
        parser.width.is_some(),
        tr!(
            "指定した見出し行が見つかりません。",
            "Could not find the specified header row.",
            "找不到指定的表头行。",
            "지정한 머리글 행을 찾을 수 없습니다."
        )
    );
    Ok(Source {
        path: path.to_path_buf(),
        sha256: hex::encode(digest.finish()),
        encoding: name.into(),
        bom,
        delimiter: parser.delimiter,
        header: parser.header_line,
        line: None,
        column: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    fn parse(bytes: &[u8], options: ImportOptions) -> Result<Vec<Input>> {
        let mut file = NamedTempFile::new()?;
        file.write_all(bytes)?;
        let mut events = Vec::new();
        read(file.path(), &options, &mut |event| {
            events.push(event);
            Ok(())
        })?;
        Ok(events)
    }

    fn standard() -> ImportOptions {
        ImportOptions {
            header: Some(1),
            ..Default::default()
        }
    }

    #[test]
    fn physical_line_numbers_and_quotes() -> Result<()> {
        let events = parse(
            b"\xef\xbb\xbfa,a,\r\n\r\n\"1\r\n2\",\"x\"\"y\",\r,,\n\n001, ,NULL",
            standard(),
        )?;
        assert_eq!(events.len(), 4);
        assert!(matches!(&events[0], Input::Header { names, .. } if names == &["a", "a", ""]));
        assert!(
            matches!(&events[1], Input::Row { line: 3, values } if values == &[Some("1\r\n2".into()), Some("x\"y".into()), Some(String::new())])
        );
        assert!(matches!(&events[2], Input::Row { line: 5, .. }));
        assert!(
            matches!(&events[3], Input::Row { line: 7, values } if values[0].as_deref() == Some("001") && values[1].as_deref() == Some(" "))
        );
        Ok(())
    }

    #[test]
    fn ambiguous_encoding_requires_a_choice() -> Result<()> {
        let bytes = b"col\n\xc2\xa2\n";
        assert!(parse(bytes, standard()).is_err());
        for enc in ["UTF-8", "CP932"] {
            let opts = ImportOptions {
                encoding: enc.into(),
                ..standard()
            };
            let rows = parse(bytes, opts)?;
            assert!(
                matches!(&rows[1],Input::Row{values,..} if values[0].as_ref().unwrap().chars().count()==if enc=="UTF-8"{1}else{2})
            );
        }
        Ok(())
    }
    #[test]
    fn legacy_and_utf16() -> Result<()> {
        let s = "無視\r名\t番号\r東京\t001";
        let options = ImportOptions {
            header: Some(2),
            ..standard()
        };
        let (sjis, _, errors) = SHIFT_JIS.encode(s);
        assert!(!errors);
        let le: Vec<_> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<_> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for bytes in [
            sjis.to_vec(),
            [b"\xff\xfe".as_slice(), &le].concat(),
            [b"\xfe\xff".as_slice(), &be].concat(),
        ] {
            let rows = parse(&bytes, options.clone())?;
            assert!(
                matches!(&rows[1], Input::Row { line: 3, values } if values[0].as_deref() == Some("東京"))
            );
        }
        Ok(())
    }

    #[test]
    fn manual_unicode_delimiter_and_headerless() -> Result<()> {
        let options = ImportOptions {
            delimiter: Some('※'),
            encoding: String::from("UTF-8"),
            header: None,
            ..standard()
        };
        let rows = parse("X※\"\"\n".as_bytes(), options)?;
        assert!(matches!(&rows[0], Input::Header { names, .. } if names == &["列1", "列2"]));
        assert!(
            matches!(&rows[1], Input::Row { line: 1, values } if values[1].as_deref() == Some(""))
        );
        Ok(())
    }

    #[test]
    fn bare_quotes_do_not_hide_separators() {
        for (separator, fallback) in [(',', '\t'), ('\t', ',')] {
            let input = format!("12\"{separator}label\r\n");
            for header in [Some(1), None] {
                assert_eq!(infer_delimiter(&input, fallback, header), separator);
            }
        }
    }

    #[test]
    fn bare_quotes_are_literal_in_headers_and_values() -> Result<()> {
        for separator in [',', '\t'] {
            let input = format!("size\"{separator}label\r\n12\"{separator}in\"side\r\n");
            let events = parse(input.as_bytes(), standard())?;
            assert_eq!(events.len(), 2);
            assert!(
                matches!(&events[0], Input::Header { names, .. } if names == &["size\"", "label"])
            );
            assert!(matches!(&events[1], Input::Row { line: 2, values }
                if values == &[Some("12\"".into()), Some("in\"side".into())]));
        }
        Ok(())
    }

    #[test]
    fn tsv_keeps_quoted_prefixes_alongside_quoted_fields() -> Result<()> {
        let events = parse(
            b"id\ttitle\tnote\r\n1\t\"Example\" edition\t\"plain\"\r\n2\t\"abc\"xyz\t\"a\"\"b\"\r\n3\t\"x\ty\r\nz\"\t\"end\" text\r\n4\tNext\t",
            standard(),
        )?;
        let expected = [
            (2, ["1", "\"Example\" edition", "plain"]),
            (3, ["2", "\"abc\"xyz", "a\"b"]),
            (4, ["3", "x\ty\r\nz", "\"end\" text"]),
            (6, ["4", "Next", ""]),
        ];
        assert_eq!(events.len(), expected.len() + 1);
        for (event, (start, cells)) in events[1..].iter().zip(expected) {
            assert!(matches!(event, Input::Row { line, values }
                if *line == start && values == &cells.map(|v| Some(v.to_owned()))));
        }
        Ok(())
    }

    #[test]
    fn tsv_quoted_prefix_can_end_at_chunk_boundary() -> Result<()> {
        let prefix = "id\ttitle\n1\t\"";
        let text = "x".repeat(CHUNK - prefix.len() - 1);
        let input = format!("{prefix}{text}\" edition");
        let events = parse(input.as_bytes(), standard())?;
        assert!(matches!(&events[1], Input::Row { values, .. }
            if values[1].as_deref() == Some(&input[prefix.len() - 1..])));
        Ok(())
    }

    #[test]
    fn malformed_input_is_rejected() {
        for input in [
            "a,b\n1",
            "x\n\"unclosed",
            "x\n\"closed\"oops",
            "a,b\n1,\"Example\" edition",
            "a\tb\n1\t\"x\ty\"oops",
            "a\tb\n1\t\"x\ny\"oops",
            "a\tb\n1\t\"x\"\"y\"oops",
            "\r\n",
        ] {
            assert!(parse(input.as_bytes(), standard()).is_err(), "{input}");
        }
        let options = ImportOptions {
            encoding: "UTF-8".into(),
            ..standard()
        };
        assert!(parse(b"a,b\nx,\xff", options).is_err());
        assert!(parse(b"\xff\xfea\0\n\0b", standard()).is_err());
    }

    #[test]
    fn utf8_and_crlf_chunk_boundaries() -> Result<()> {
        let s = format!("a\n{}東\n", "x".repeat(CHUNK - 3));
        let events = parse(s.as_bytes(), standard())?;
        assert!(
            matches!(&events[1], Input::Row { values, .. } if values[0].as_ref().unwrap().ends_with('東'))
        );
        let s = format!("a\n{} \r\nb", "x".repeat(CHUNK - 4));
        let events = parse(s.as_bytes(), standard())?;
        assert!(matches!(&events[2], Input::Row { line: 3, .. }));
        Ok(())
    }

    #[test]
    fn raw_keeps_headers_widths_and_physical_positions() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        file.write_all(b"title\r\nkey\tvalue\r\n\r\nname\tamount\tcomment\r\n\"abc\r\ndef\"\t123\t\r\ncount\t1\r\nend")?;
        let mut widths = Vec::new();
        let mut rows = Vec::new();
        read_raw(
            file.path(),
            &ImportOptions {
                header: Some(4),
                ..standard()
            },
            &mut |event| {
                match event {
                    Input::Header { names, format } => {
                        assert_eq!(names, ["列1"]);
                        assert!(format.contains("タブ"));
                        widths.push(names.len());
                    }
                    Input::Widen(width) => widths.push(width),
                    Input::Row { line, values } => rows.push((line, values)),
                    Input::Sheets(_) => panic!("unexpected sheet"),
                }
                Ok(())
            },
        )?;
        assert_eq!(widths, [1, 2, 3]);
        assert_eq!(
            rows.iter()
                .map(|(line, values)| (*line, values.len()))
                .collect::<Vec<_>>(),
            [(1, 1), (2, 2), (4, 3), (5, 3), (7, 2), (8, 1)]
        );
        assert_eq!(rows[3].1[0].as_deref(), Some("abc\r\ndef"));
        assert_eq!(rows[3].1[2].as_deref(), Some(""));
        Ok(())
    }

    #[test]
    fn inferred_separator_ignores_leading_title_and_embedded_quotes() {
        assert_eq!(
            infer_delimiter("Title\nm,x\na;b;c\n1;2;\"p,q\"\n3;4;5", ',', None),
            ';'
        );
        assert_eq!(
            infer_delimiter("Title\nA|B\n1|2\nx|y|z\n3|4|5", '\t', None),
            '|'
        );
    }

    #[test]
    fn raw_width_changes_do_not_hide_parse_errors() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        file.write_all(b"head\na,b\n1,\"broken\n")?;
        let e = read_raw(file.path(), &standard(), &mut |_| Ok(())).unwrap_err();
        assert!(e.to_string().contains("3行目"));
        let e = read_raw(file.path(), &standard(), &mut |event| {
            if matches!(event, Input::Widen(_)) {
                bail!("cancel");
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(e.to_string(), "cancel");
        Ok(())
    }

    #[test]
    fn cancellation_is_propagated() -> Result<()> {
        let mut file = NamedTempFile::new()?;
        file.write_all(b"a\n1\n2\n3\n")?;
        let mut count = 0;
        let res = read(file.path(), &standard(), &mut |_| {
            count += 1;
            ensure!(count < 2, "stop");
            Ok(())
        });
        assert_eq!(res.unwrap_err().to_string(), "stop");
        assert_eq!(count, 2);
        Ok(())
    }
}
