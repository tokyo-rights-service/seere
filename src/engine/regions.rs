//! A partition is a bounded projection of the original rows, never a second
//! copy of the file. The physical line and dense row id have different roles.
use super::*;

impl Worker {
    pub(super) fn partition(
        &self,
        raw: Table,
        mut parts: Vec<Part>,
        first: u64,
        last: u64,
        profiles: Vec<NumberProfile>,
    ) -> Result<Table> {
        // All keeps original source positions, including header and trailer records.
        let all = Part {
            label: Kind::All.label(0),
            start: first,
            end: last,
            first: 1,
            last: raw.names.len(),
            headers: 0,
            exclude: None,
            kind: Kind::All,
        };
        if parts.is_empty() {
            parts.push(Part {
                label: Kind::Data.label(1),
                kind: Kind::Data,
                headers: 1,
                ..all.clone()
            });
        }
        let single = parts.len() == 1
            && parts[0].start == first
            && parts[0].end == last
            && parts[0].first == 1
            && parts[0].last == all.last
            && parts[0].kind == Kind::Data
            && parts[0].headers == 1;

        let mut tables = Vec::new();
        let mut active = 0;
        let mut best = (false, 0);
        let mut cached = single.then_some(profiles);
        for part in parts {
            self.check()?;
            let t = self.project(&raw, &part, cached.take())?;
            let score = (part.kind == Kind::Data, t.total);
            if score > best {
                best = score;
                active = tables.len();
            }
            tables.push((part, t));
        }
        let mut result = tables[active].1.clone();
        tables.push((all, raw));
        result.catalog = Some(Box::new(Catalog { tables, active }));
        Ok(result)
    }

    pub fn region(&self, raw: &Table, part: &Part) -> Result<Table> {
        ensure!(
            raw.projection.is_none() && part.kind == Kind::Data,
            tr!(
                "元の表から範囲を指定してください",
                "Select a range in the source table",
                "请在原表中选择范围",
                "원본 표에서 범위를 지정하세요"
            )
        );
        self.project(raw, part, None)
    }

    pub fn position(&self, raw: &Table, line: u64) -> Result<u64> {
        Ok(self.bounds(raw, line, line)?.0 - 1)
    }
    fn bounds(&self, raw: &Table, start: u64, end: u64) -> Result<(u64, u64)> {
        let bounds=self.db.query_row(&format!("SELECT coalesce(min(rid),0),coalesce(max(rid),0) FROM {} WHERE line BETWEEN {start} AND {end}",raw.id()),[],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,u64>(1)?)))?;
        ensure!(
            bounds.0 > 0,
            tr!(
                "範囲内にレコードがありません",
                "No records in this range",
                "该范围内没有记录",
                "범위 안에 레코드가 없습니다"
            )
        );
        Ok(bounds)
    }

    pub fn inspect(&self, raw: &Table, p: &Part) -> Result<(u64, u64, Vec<Row>)> {
        let (start, end) = self.bounds(raw, p.start, p.end)?;
        let mut total = (end - start + 1)
            .checked_sub(p.headers as u64)
            .context(tr!(
                "見出しが範囲を超えています",
                "Headers extend beyond the range",
                "表头超出范围",
                "머리글이 범위를 벗어납니다"
            ))?;
        if let Some((a, b)) = p.exclude {
            ensure!(
                p.start <= a && a <= b && b <= p.end,
                tr!(
                    "除外する区間を確認してください",
                    "Check the range to exclude",
                    "请检查要排除的范围",
                    "제외할 범위를 확인하세요"
                )
            );
            let (lo, hi) = self.bounds(raw, a, b)?;
            ensure!(
                lo >= start + p.headers as u64,
                tr!(
                    "見出しと重ならない明細の区間を指定してください",
                    "Select data rows that do not overlap the headers",
                    "请选择与表头不重叠的明细行",
                    "머리글과 겹치지 않는 데이터 행을 지정하세요"
                )
            );
            total -= hi - lo + 1;
        }
        ensure!(
            p.first >= 1 && p.first <= p.last && p.last <= raw.names.len(),
            tr!(
                "列範囲を確認してください",
                "Check the column range",
                "请检查列范围",
                "열 범위를 확인하세요"
            )
        );
        let end_col = p.last.min(p.first + 7);
        let columns = (p.first - 1..end_col)
            .map(|i| format!("left(c{i}, 13)"))
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = self.db.prepare(&format!(
            "SELECT line,{columns} FROM {} WHERE rid BETWEEN {start} AND {} ORDER BY rid",
            raw.id(),
            end.min(start + 3)
        ))?;
        let mut rows = stmt.query([])?;
        let mut result = vec![];
        while let Some(row) = rows.next()? {
            let mut cells = vec![None; end_col];
            for (i, c) in cells[p.first - 1..].iter_mut().enumerate() {
                *c = row.get(i + 1)?;
            }
            result.push((row.get(0)?, cells));
        }
        Ok((total, raw.total - total - p.headers as u64, result))
    }

    fn project(&self, raw: &Table, p: &Part, cached: Option<Vec<NumberProfile>>) -> Result<Table> {
        self.check()?;
        ensure!(
            p.start >= 1
                && p.end >= p.start
                && p.end <= i64::MAX as u64
                && p.headers <= 32
                && p.first >= 1
                && p.first <= p.last
                && p.last <= raw.names.len(),
            tr!(
                "表の範囲が正しくありません",
                "Invalid table range",
                "表格范围无效",
                "표 범위가 잘못되었습니다"
            )
        );
        let width = p.last - p.first + 1;
        let id = raw.id();
        let (start, end) = if cached.is_some() {
            (1, raw.total)
        } else {
            self.bounds(raw, p.start, p.end)?
        };
        ensure!(
            start != 0 && end >= start,
            tr!(
                "範囲内にレコードがありません",
                "No records in this range",
                "该范围内没有记录",
                "범위 안에 레코드가 없습니다"
            )
        );
        let skip = start - 1 + p.headers as u64;
        ensure!(
            skip <= end,
            tr!(
                "見出しの行数が選択範囲のレコード数を超えています",
                "More header rows than records in the selected range",
                "表头行数超过所选范围的记录数",
                "머리글 행 수가 선택 범위의 레코드 수를 초과합니다"
            )
        );
        let columns = (p.first - 1..p.last)
            .enumerate()
            .map(|(i, c)| format!("c{c} AS c{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut names = vec![String::new(); width];
        let mut header_line = None;
        if p.headers > 0 {
            let mut stmt = self.db.prepare(&format!(
                "SELECT line,{columns} FROM {id} WHERE rid BETWEEN {start} AND {skip} ORDER BY rid"
            ))?;
            let mut rows = stmt.query([])?;
            let mut size = 0;
            while let Some(row) = rows.next()? {
                if header_line.is_none() {
                    header_line = Some(usize::try_from(row.get::<_, u64>(0)?)?);
                }
                for (col, name) in names.iter_mut().enumerate() {
                    if let Some(value) = row.get::<_, Option<String>>(col + 1)?
                        && !value.trim().is_empty()
                        && *name != value
                    {
                        size += value.len();
                        ensure!(
                            size <= 64 * 1024 * 1024,
                            tr!(
                                "見出しが大きすぎます",
                                "Headers are too large",
                                "表头过大",
                                "머리글이 너무 큽니다"
                            )
                        );
                        if !name.is_empty() {
                            name.push_str(" / ");
                        }
                        name.push_str(&value);
                    }
                }
            }
        }
        for (j, name) in names.iter_mut().enumerate() {
            if name.is_empty() && (!raw.sheets.is_empty() || p.headers == 0) {
                *name = trf!("列{}", "Column {}", "列{}", "열 {}", p.first + j);
            }
        }
        let (removed, offset, filter) = if let Some((a, b)) = p.exclude {
            ensure!(
                p.start <= a && a <= b && b <= p.end,
                tr!(
                    "除外する区間を確認してください",
                    "Check the range to exclude",
                    "请检查要排除的范围",
                    "제외할 범위를 확인하세요"
                )
            );
            let (lo, hi) = self.bounds(raw, a, b)?;
            ensure!(
                lo > skip,
                tr!(
                    "見出しと重ならない明細の区間を指定してください",
                    "Select data rows that do not overlap the headers",
                    "请选择与表头不重叠的明细行",
                    "머리글과 겹치지 않는 데이터 행을 지정하세요"
                )
            );
            let n = hi - lo + 1;
            (
                n,
                format!("-CASE WHEN rid>{hi} THEN {n} ELSE 0 END"),
                format!(" AND rid NOT BETWEEN {lo} AND {hi}"),
            )
        } else {
            (0, String::new(), String::new())
        };
        let mut table=Table{
            first_column: p.first,
            original: raw.original.clone().filter(|_| p.headers <= 1).map(|mut source| {
                source.header = header_line;
                source
            }),
            lease:raw.lease.clone(),names,scales:vec![],inferred:vec![],
            total:end-skip-removed,format:raw.format.clone(),sheets:raw.sheets.clone(),
            source:raw.source.clone(),catalog:None,max_payload:raw.max_payload,
            projection:Some(format!("(SELECT rid-{skip}{offset} AS rid,line,{columns} FROM {id} WHERE rid>{skip} AND rid<={end}{filter})").into())
        };
        let profiles = match cached {
            Some(profiles) => profiles,
            None => self.profile_region(&table)?,
        };
        table.apply_profiles(profiles);
        if p.kind != Kind::Data {
            table.inferred.clear();
        }
        Ok(table)
    }

    // Stream borrowed Arrow values for detected subsections and manual edits.
    // The common rectangular path already inferred all columns while reading.
    fn profile_region(&self, table: &Table) -> Result<Vec<NumberProfile>> {
        use duckdb::arrow::array::{Array, LargeStringArray, StringArray, StringViewArray};
        let mut profiles = vec![NumberProfile::default(); table.names.len()];
        let mut stmt = self
            .db
            .prepare(&format!("SELECT * EXCLUDE (rid,line) FROM {}", table.id()))?;
        for batch in stmt.stream_arrow([])? {
            let batch = batch?;
            for (col, profile) in batch.columns().iter().zip(&mut profiles) {
                self.check()?;
                if let Some(a) = col.as_any().downcast_ref::<StringArray>() {
                    a.iter().flatten().for_each(|v| profile.observe(v));
                } else if let Some(a) = col.as_any().downcast_ref::<LargeStringArray>() {
                    a.iter().flatten().for_each(|v| profile.observe(v));
                } else if let Some(a) = col.as_any().downcast_ref::<StringViewArray>() {
                    a.iter().flatten().for_each(|v| profile.observe(v));
                } else {
                    bail!(tr!(
                        "範囲の列形式を判別できません",
                        "Cannot identify the column format in this range",
                        "无法识别该范围内的列格式",
                        "이 범위의 열 형식을 확인할 수 없습니다"
                    ));
                }
            }
        }
        Ok(profiles)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "opt-in local fixture, logs only structural information"]
    fn local_partitions() -> Result<()> {
        let store = Store::new()?;
        let w = store.worker()?;
        let path = std::env::var("SEERE_TABLE_FILE")?;
        let t = w.import(Path::new(&path), &Default::default(), |_| {})?;
        let tables = &t.catalog.as_ref().unwrap().tables;
        let mut counts = Vec::new();
        for (p, s) in tables {
            eprintln!(
                "{:?} {}..{} headers={} width={} rows={} numeric={:?}",
                p.kind,
                p.start,
                p.end,
                p.headers,
                s.names.len(),
                s.total,
                s.initial_view()
                    .cols
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.numeric)
                    .map(|(i, _)| i + 1)
                    .collect::<Vec<_>>()
            );
            if p.kind == Kind::Data {
                counts.push(s.total.to_string());
            }
        }
        assert_eq!(counts.join(","), std::env::var("SEERE_TABLE_COUNTS")?);
        Ok(())
    }
}

#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    fn multiple_tables_share_storage_but_keep_separate_totals_and_keys() -> Result<()> {
        let db = Store::new()?;
        let w = db.worker()?;
        let path = db.dir.path().join("data.tsv");
        fs::write(&path, include_bytes!("../../examples/multiple-tables.tsv"))?;
        let t = w.import(&path, &Default::default(), |_| {})?;
        let c = t.catalog.as_ref().unwrap();
        assert_eq!(c.active, 1);
        assert_eq!(
            c.tables.iter().map(|(_, t)| t.total).collect::<Vec<_>>(),
            [2, 8, 1, 8, 21]
        );
        let a = &c.tables[1].1;
        let b = &c.tables[3].1;
        let raw = &c.tables[4].1;
        assert!(Arc::ptr_eq(&a.lease, &b.lease));
        let mut av = a.initial_view();
        let bv = b.initial_view();
        assert!(!av.cols[0].numeric);
        assert_eq!(w.page(a, &av)?.summary[2], "合計 239");
        assert_eq!(w.page(b, &bv)?.summary[1], "合計 130");
        assert_eq!(w.distinct(a, &av, 1)?.total, 3);
        let cmp = w.compare(
            a,
            &av,
            b,
            &bv,
            &[Mapping::default()],
            &[Mapping {
                left: 2,
                right: 1,
                numeric: true,
                unique: false,
            }],
        )?;
        assert_eq!(cmp.total, 8);
        assert_eq!(cmp.first_column, 1);
        av.cols[1].filters.push((Op::Equal, "果物".into()));
        let filtered = w.page(a, &av)?;
        assert_eq!(filtered.count, 3);
        assert_eq!(filtered.summary[2], "合計 83");
        av.cols[1].filters.push((Op::Equal, "穀類".into()));
        assert_eq!(w.distinct(a, &av, 1)?.total, 2);
        assert!(
            w.import(
                &path,
                &ImportOptions {
                    strict: true,
                    ..Default::default()
                },
                |_| {}
            )
            .is_err()
        );
        let p = Part {
            first: 2,
            last: 4,
            headers: 1,
            exclude: Some((5, 7)),
            ..c.tables[1].0.clone()
        };
        let (n, out, preview) = w.inspect(raw, &p)?;
        assert_eq!((n, out, preview[0].0), (5, 15, 3));
        assert_eq!(preview[0].1[1].as_deref(), Some("分類"));
        let custom = w.region(raw, &p)?;
        assert_eq!(raw.first_column, 1);
        assert_eq!(custom.first_column, 2);
        assert_eq!(custom.names, ["分類", "入庫", "出庫"]);
        let mut v = custom.initial_view();
        assert_eq!(w.distinct(&custom, &v, 0)?.first_column, 1);
        let page = w.page(&custom, &v)?;
        assert_eq!(
            page.rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            [4, 8, 9, 10, 11]
        );
        assert_eq!(page.summary[1], "合計 150");
        v.size = 1;
        v.page = 1;
        assert_eq!(w.page(&custom, &v)?.rows[0].0, 8);
        assert_eq!(w.position(raw, 8)?, 7);
        v.cols[0].filters = vec![(Op::Equal, "穀類".into()), (Op::Equal, "野菜".into())];
        assert_eq!(w.page(&custom, &v)?.rows[0].0, 11);
        let path = db.dir.path().join("selection.tsv");
        w.save(
            &custom,
            &v,
            2,
            &mut crate::export::Destination::capture(&path)?,
            false,
            true,
        )?;
        assert_eq!(
            fs::read_to_string(path)?,
            "分類\t入庫\t出庫\r\n穀類\t17\t5\r\n野菜\t50\t11\r\n"
        );
        Ok(())
    }

    #[test]
    fn full_source_precision_and_summary_after_a_gap() -> Result<()> {
        let db = Store::new()?;
        let w = db.worker()?;
        let path = db.dir.path().join("data.csv");
        fs::write(&path, "A,1.25\nB,2\nC,3\n")?;
        let t = w.import(&path, &Default::default(), |_| {})?;
        let raw = &t.catalog.as_ref().unwrap().tables.last().unwrap().1;
        let mut v = raw.initial_view();
        assert!(!v.cols[1].numeric);
        v.cols[1].set_numeric(true);
        assert_eq!(w.page(raw, &v)?.summary[1], "合計 6.25");
        fs::write(&path, format!("A,1.25\nB,{}\nC,3\n", "1".repeat(37)))?;
        let t = w.import(&path, &Default::default(), |_| {})?;
        assert_eq!(
            t.catalog.as_ref().unwrap().tables.last().unwrap().1.scales[1],
            39
        );
        fs::write(&path, "name,amount\nA,1\nB,2\n\nsum,3")?;
        let t = w.import(&path, &Default::default(), |_| {})?;
        assert_eq!(w.page(&t, &t.initial_view())?.summary[1], "合計 3");
        assert_eq!(t.catalog.unwrap().tables[1].0.kind, Kind::Suspect);
        fs::write(&path, "name,amount\nA,1\n\nB,pending\nC,2")?;
        let t = w.import(&path, &Default::default(), |_| {})?;
        assert_eq!(t.total, 3);
        assert!(!t.initial_view().cols[1].numeric);
        Ok(())
    }
}
