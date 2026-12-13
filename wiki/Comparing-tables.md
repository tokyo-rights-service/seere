# Comparing tables

Use **集計して比較** (Group and compare) when the order, names or number of rows differ. seere groups each table independently, then matches groups using the keys you choose. Each input includes **all rows matching that table's current filters**. You can choose two data tables in one file, including tables from different worksheets you have already opened. Check the source ranges and match columns by meaning before running the comparison.

## Compare the examples

1. Download [left.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/left.csv) and [right.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/right.csv) as raw files. Open both as UTF-8 with comma delimiters and headers on row 1. Wait for three rows on the left and four on the right. Clear any column filters.
2. Choose **集計して比較**. Set **左** (left) to `left.csv` and **右** (right) to `right.csv`. Use **入替** to swap the inputs if needed.
3. Under **グループ化する列** (Group by), use **＋ 追加** to make three key pairs. Leave **数字とする** (Treat as numeric) off for each key to preserve codes such as `01`.
4. Under **集計項目** (Metrics), add the three remaining pairs. Select the methods shown below. **合計** (Sum) uses numbers automatically. Keep the tags as text for **ユニーク件数** (Distinct count).

| Left column | Right column | Use |
| --- | --- | --- |
| グループ | グループ番号 | Group key |
| 区分 | 分類 | Category key |
| 種別 | タイプ | Type key |
| 数量 | 個数 | 合計 · Sum of units |
| 得点 | スコア | 合計 · Sum of points |
| タグ | ラベル | ユニーク件数 · Distinct tags |

Choose **比較を実行** (Run comparison). Each metric below shows left → right followed by **差** (right minus left).

| Combined key | Units | Points | Distinct tags |
| --- | --- | --- | --- |
| `01, a, x` | 5 → 8 (+3) | 120 → 120 (0) | 1 → 2 (+1) |
| `01, a, y` | 4 → 4 (0) | 80 → 70 (−10) | 1 → 1 (0) |

Select the first result and choose the **右** button to inspect its three source rows. Their tags are `p`, `q` and `p`. The other group also contains `q`, so adding the two group counts would double-count that tag. To count tags across the file, use **ユニーク件数** on the original right tab.

## Read the status and row counts

**集計値一致** means every chosen metric agrees. Check **左行数** and **右行数** separately because equal totals can come from different row counts. **差あり** means at least one metric differs.

**左のみ** or **右のみ** means a key occurs on just one side. The missing side appears as a dash and contributes zero to the difference. Check the status even when the difference is zero.

If comparison stops, check the side and first source row in the message. Blank keys, blanks in a sum column and failed numeric conversions block comparison. Distinct counts omit blanks. Review the [column filters](Working-with-columns.md) and the numeric settings for each pair, then run the comparison again.
