//! Compare independently aggregated snapshots. Every user filter is bound,
//! while column identifiers and aliases are generated from integer indices.
use super::*;

#[derive(Clone, Debug, Default)]
pub struct Mapping {
    pub left: usize,
    pub right: usize,
    pub numeric: bool,
    pub unique: bool,
}

fn scale(m: &Mapping, lt: &Table, rt: &Table, numeric: bool) -> Result<usize> {
    ensure!(
        m.left < lt.names.len() && m.right < rt.names.len(),
        tr!(
            "左右の列を選択してください",
            "Select columns on both sides",
            "请选择左右两侧的列",
            "양쪽 열을 선택하세요"
        )
    );
    let scale = if numeric {
        lt.scales[m.left].max(rt.scales[m.right])
    } else {
        0
    };
    ensure!(
        scale <= 38,
        tr!(
            "比較対象の数値が38桁に収まりません",
            "A number to compare exceeds 38 digits",
            "待比较的数值超过 38 位",
            "비교할 숫자가 38자리를 초과합니다"
        )
    );
    Ok(scale)
}

impl Worker {
    /// The result starts with all keys, status, left/right row counts, then
    /// one left/right/difference triple per metric. Missing sides stay NULL.
    pub fn compare(
        &self,
        lt: &Table,
        lv: &View,
        rt: &Table,
        rv: &View,
        keys: &[Mapping],
        metrics: &[Mapping],
    ) -> Result<Table> {
        ensure!(
            !keys.is_empty() && !metrics.is_empty(),
            tr!(
                "キーと集計項目を1つ以上指定してください",
                "Select at least one key and one metric",
                "请至少指定一个键和一个汇总项",
                "키와 집계 항목을 각각 하나 이상 지정하세요"
            )
        );
        let mut out = Table::new(self.retired.clone());
        out.max_payload =
            lt.max_payload.max(rt.max_payload) + 64 * (keys.len() + metrics.len() * 3 + 3);
        out.source = lt.source.clone();
        for path in &rt.source {
            if !out.source.contains(path) {
                out.source.push(path.clone());
            }
        }
        out.format = tr!(
            "集計比較（右 − 左）",
            "Comparison (right − left)",
            "汇总比较（右 − 左）",
            "집계 비교 (오른쪽 − 왼쪽)"
        )
        .into();
        let mut join = Vec::new();
        let mut result = Vec::new();
        let mut key_cols = Vec::new();
        let mut equality = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            ensure!(
                !keys[..i]
                    .iter()
                    .any(|a| a.left == k.left || a.right == k.right),
                tr!(
                    "同じキー列を複数回指定できません",
                    "Use each key column only once",
                    "不能重复指定同一键列",
                    "같은 키 열을 여러 번 지정할 수 없습니다"
                )
            );
            scale(k, lt, rt, k.numeric)?;
            // A text key can still be interpreted as a number in a derived view.
            out.scales.push(lt.scales[k.left].max(rt.scales[k.right]));
            out.names.push(lt.names[k.left].clone());
            key_cols.push(format!("k{i}"));
            join.push(format!("l.k{i}=r.k{i}"));
            result.push(format!("coalesce(l.k{i},r.k{i})"));
        }
        out.names.extend(
            [
                tr!("状態", "Status", "状态", "상태"),
                tr!("左行数", "Left rows", "左侧行数", "왼쪽 행 수"),
                tr!("右行数", "Right rows", "右侧行数", "오른쪽 행 수"),
            ]
            .map(String::from),
        );
        out.scales.extend([0; 3]);
        let mut triples = Vec::new();
        for (i, m) in metrics.iter().enumerate() {
            ensure!(
                !metrics[..i]
                    .iter()
                    .any(|a| a.left == m.left && a.right == m.right && a.unique == m.unique),
                tr!(
                    "同じ集計項目が重複しています",
                    "Duplicate metric",
                    "汇总项重复",
                    "집계 항목이 중복되었습니다"
                )
            );
            let s = scale(m, lt, rt, !m.unique)?;
            let method = if m.unique {
                Aggregate::Distinct
            } else {
                Aggregate::Sum
            }
            .label();
            out.names.extend([
                trf!(
                    "左 {} {method}",
                    "Left {} {method}",
                    "左 {} {method}",
                    "왼쪽 {} {method}",
                    lt.names[m.left]
                ),
                trf!(
                    "右 {} {method}",
                    "Right {} {method}",
                    "右 {} {method}",
                    "오른쪽 {} {method}",
                    rt.names[m.right]
                ),
                trf!(
                    "差 {} {method}",
                    "Difference {} {method}",
                    "差值 {} {method}",
                    "차이 {} {method}",
                    lt.names[m.left]
                ),
            ]);
            out.scales.extend([s; 3]);
            let zero = if m.unique {
                "0".into()
            } else {
                format!("'0'::DECIMAL(38,{s})")
            };
            triples.extend([
                format!("l.m{i}"),
                format!("r.m{i}"),
                format!("coalesce(r.m{i},{zero}) - coalesce(l.m{i},{zero})"),
            ]);
            equality.push(format!("l.m{i}=r.m{i}"));
        }
        result.push(format!(
            "CASE WHEN l.n IS NULL THEN ? WHEN r.n IS NULL THEN ?
                              WHEN {} THEN ? ELSE ? END",
            equality.join(" AND ")
        ));
        result.extend(["l.n".into(), "r.n".into()]);
        result.extend(triples);
        let groups = key_cols.join(",");

        let mut params = Vec::new();
        let mut sides = Vec::new();
        for (t, view, left, label) in [
            (lt, lv, true, tr!("左", "Left", "左侧", "왼쪽")),
            (rt, rv, false, tr!("右", "Right", "右侧", "오른쪽")),
        ] {
            self.check()?;
            let (filter, values) = conditions(t, view)?;
            let mut fields = Vec::new();
            let mut invalid = Vec::new();
            for (i, k) in keys.iter().enumerate() {
                let col = if left { k.left } else { k.right };
                let mut x = expr(t, col, k.numeric)?;
                if k.numeric {
                    // Align before the join. Never let an implicit coercion round keys.
                    x = format!("TRY_CAST(({x}) AS DECIMAL(38,{}))", out.scales[i]);
                }
                invalid.push(format!("({x}) IS NULL"));
                fields.push(format!("({x}) AS k{i}"));
            }
            fields.push("count(*) AS n".into());
            for (i, m) in metrics.iter().enumerate() {
                let col = if left { m.left } else { m.right };
                let x = expr(t, col, !m.unique || m.numeric)?;
                if m.unique {
                    if m.numeric {
                        invalid.push(format!("(nullif(c{col},'') IS NOT NULL AND ({x}) IS NULL)"));
                    }
                    fields.push(format!("count(DISTINCT ({x})) AS m{i}"));
                } else {
                    let s = out.scales[keys.len() + 3 + 3 * i];
                    let aligned = format!("TRY_CAST(({x}) AS DECIMAL(38,{s}))");
                    invalid.push(format!("({aligned}) IS NULL"));
                    fields.push(format!("sum({aligned}) AS m{i}"));
                }
            }
            let from = format!("FROM {}{filter}", t.id());
            let and = if filter.is_empty() { "WHERE" } else { "AND" };
            let check = format!(
                "SELECT count(*),min(line) {from} {and} ({})",
                invalid.join(" OR ")
            );
            let (bad, first): (i64, Option<i64>) =
                self.db
                    .query_row(&check, params_from_iter(values.iter()), |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
            if let Some(line) = first {
                bail!(trf!(
                    "{label}の表に空のキー・合計対象の空欄・数値変換失敗が計{bad}行あります（先頭の元行 {line}）。条件を確認してください",
                    "{label} table has {bad} rows with blank keys, blank values to sum or invalid numbers. Check the conditions starting at source row {line}.",
                    "{label}表有 {bad} 行存在空键、求和项为空或数字转换失败（首个原始行 {line}）。请检查条件。",
                    "{label} 표에서 키나 합계 대상이 비어 있거나 숫자 변환에 실패한 행이 {bad}개입니다. 원본 {line}행부터 조건을 확인하세요."
                ));
            }
            params.extend(values);
            sides.push(format!(
                "SELECT {} {from} GROUP BY {groups}",
                fields.join(",")
            ));
        }
        self.check()?;
        // The two filtered CTEs precede the status CASE in the SQL below.
        params.extend(
            [
                tr!("右のみ", "Right only", "仅右侧", "오른쪽만"),
                tr!("左のみ", "Left only", "仅左侧", "왼쪽만"),
                tr!("集計値一致", "Totals match", "汇总值相同", "집계값 일치"),
                tr!("差あり", "Difference", "有差异", "차이 있음"),
            ]
            .map(String::from),
        );
        let cols = (0..result.len())
            .map(|i| format!("c{i} VARCHAR"))
            .collect::<Vec<_>>()
            .join(",");
        let select = result
            .iter()
            .map(|v| format!("({v})::VARCHAR"))
            .collect::<Vec<_>>()
            .join(",");
        self.db.execute_batch(&format!(
            "CREATE TABLE {} (rid BIGINT, line BIGINT, {cols})",
            out.id()
        ))?;
        let sql = format!(
            "INSERT INTO {} WITH l AS ({}), r AS ({})
             SELECT seq, seq, * EXCLUDE (seq) FROM (
               SELECT row_number() OVER (ORDER BY {}) AS seq, {select}
               FROM l FULL OUTER JOIN r ON {}
             )",
            out.id(),
            sides[0],
            sides[1],
            result[..keys.len()].join(","),
            join.join(" AND ")
        );
        self.db
            .execute(&sql, params_from_iter(params.iter()))
            .context(tr!(
                "集計比較に失敗しました。合計と差の桁数や作業領域を確認してください",
                "Comparison failed. Check the precision of sums and differences and available disk space.",
                "汇总比较失败。请检查合计和差值的位数以及可用磁盘空间。",
                "집계 비교에 실패했습니다. 합계와 차이의 자릿수, 디스크 여유 공간을 확인하세요."
            ))?;
        self.check()?;
        out.total = self
            .db
            .query_row(&format!("SELECT count(*) FROM {}", out.id()), [], |r| {
                r.get::<_, i64>(0)
            })? as u64;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(w: &Worker, body: &str) -> Result<Table> {
        let f = tempfile::Builder::new().suffix(".csv").tempfile()?;
        fs::write(f.path(), body)?;
        w.import(f.path(), &ImportOptions::default(), |_| {})
    }
    fn pair(left: usize, right: usize) -> Mapping {
        Mapping {
            left,
            right,
            ..Default::default()
        }
    }
    fn results(w: &Worker, t: &Table) -> Result<Vec<String>> {
        let mut stmt =
            w.db.prepare(&format!("SELECT * FROM {} ORDER BY rid", t.id()))?;
        let mut rows = stmt.query([])?;
        let mut data = Vec::new();
        while let Some(row) = rows.next()? {
            let fields = (0..t.names.len())
                .map(|i| {
                    row.get::<_, Option<String>>(i + 2)
                        .map(|o| o.unwrap_or_else(|| "—".to_owned()))
                })
                .collect::<duckdb::Result<Vec<String>>>()?;
            data.push(fields.join(","));
        }
        Ok(data)
    }

    #[test]
    fn localized_totals_and_comparison_preserve_source_text() -> Result<()> {
        use crate::i18n::{Language::*, set_language};

        let w = Store::new()?.worker()?;
        for (language, sum, status, difference) in [
            (Ja, "合計", "状態", "差あり"),
            (En, "Sum", "Status", "Difference"),
            (Zh, "合计", "状态", "有差异"),
            (Ko, "합계", "상태", "차이 있음"),
        ] {
            set_language(language);
            // The header and key deliberately match Japanese UI strings.
            let left = input(&w, "状態,数量\n合計,3\nother,2\n")?;
            let right = input(&w, "状態,数量\n合計,4\nother,2\n")?;
            let mut view = left.initial_view();
            assert_eq!(w.page(&left, &view)?.summary[1], format!("{sum} 5"));
            view.cols[0].filters.push((Op::Equal, "合計".into()));
            assert_eq!(w.page(&left, &view)?.summary[1], format!("{sum} 3"));
            let result = w.compare(&left, &view, &right, &view, &[pair(0, 0)], &[pair(1, 1)])?;
            assert_eq!(&result.names[..2], ["状態", status]);
            assert_eq!(
                results(&w, &result)?,
                [format!("合計,{difference},1,1,3,4,1")]
            );
        }
        Ok(())
    }

    #[test]
    fn compound_and_mixed_metrics() -> Result<()> {
        let worker = Store::new()?.worker()?;
        let l = input(
            &worker,
            "A,B,C,D,E,F\n01,a,x,2,70,p\n01,a,x,3,50,p\n01,a,y,4,80,q\n",
        )?;
        let r = input(
            &worker,
            "X,W,Y,V,Z,U\na,p,x,2,01,20\na,q,x,2,01,50\na,p,x,4,01,50\na,q,y,4,01,70\n",
        )?;
        let view = View::new(6);
        let out = worker.compare(
            &l,
            &view,
            &r,
            &view,
            &[pair(0, 4), pair(1, 0), pair(2, 2)],
            &[
                pair(3, 3),
                pair(4, 5),
                Mapping {
                    unique: true,
                    ..pair(5, 1)
                },
            ],
        )?;
        assert_eq!(out.total, 2);
        assert_eq!(out.scales.len(), out.names.len());
        assert_eq!(
            results(&worker, &out)?,
            [
                "01,a,x,差あり,2,3,5,8,3,120,120,0,1,2,1",
                "01,a,y,差あり,1,1,4,4,0,80,70,-10,1,1,0"
            ]
        );
        Ok(())
    }

    #[test]
    fn filtered_decimal_and_missing_sides() -> Result<()> {
        let w = Store::new()?.worker()?;
        let l = input(&w, "K,M\n001,0.1\n1,0.2\n3,0\n9,\n")?;
        let r = input(&w, "K,M\n1,0.30\n2,0.21\n4,?")?;
        let mut lv = View::new(2);
        let mut rv = View::new(2);
        let keys = [Mapping {
            numeric: true,
            ..pair(0, 0)
        }];
        let metrics = [pair(1, 1)];
        assert!(
            w.compare(&l, &lv, &r, &rv, &keys, &metrics)
                .unwrap_err()
                .to_string()
                .contains("左")
        );
        lv.cols[0].filters.push((Op::NotEqual, "9".into()));
        assert!(
            w.compare(&l, &lv, &r, &rv, &keys, &metrics)
                .unwrap_err()
                .to_string()
                .contains("右")
        );
        rv.cols[0].filters = vec![(Op::Equal, "1".into()), (Op::Equal, "2".into())];
        let out = w.compare(&l, &lv, &r, &rv, &keys, &metrics)?;
        assert_eq!(
            results(&w, &out)?,
            [
                "1,集計値一致,2,1,0.30,0.30,0.00",
                "2,右のみ,—,1,—,0.21,0.21",
                "3,左のみ,1,—,0.00,—,0.00"
            ]
        );
        Ok(())
    }

    #[test]
    fn no_rounding_or_silent_overflow() -> Result<()> {
        let w = Store::new()?.worker()?;
        let v = View::new(2);
        let keys = [Mapping {
            numeric: true,
            ..pair(0, 0)
        }];
        let metrics = [pair(1, 1)];
        let l = input(&w, "K,V\n9007199254740992,1\n")?;
        let r = input(&w, "K,V\n9007199254740993.1,0.02\n")?;
        let out = w.compare(&l, &v, &r, &v, &keys, &metrics)?;
        assert_eq!(
            results(&w, &out)?,
            [
                "9007199254740992.0,左のみ,1,—,1.00,—,-1.00",
                "9007199254740993.1,右のみ,—,1,—,0.02,0.02"
            ]
        );
        let overflow = input(&w, &format!("K,V\n1,{}\n1,1\n", "9".repeat(38)))?;
        assert!(w.compare(&l, &v, &overflow, &v, &keys, &metrics).is_err());
        let bad_key = input(&w, "K,V\n,4\n")?;
        assert!(w.compare(&bad_key, &v, &l, &v, &keys, &metrics).is_err());
        Ok(())
    }
}
