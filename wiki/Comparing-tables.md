# Comparing tables

Use **Compare totals** when the order, names or number of rows differ. seere groups each table independently, then matches groups using the keys you choose. Each input includes **all rows matching that table's current filters**. You can choose two data tables in one file, including tables from different worksheets you have already opened. Check the source ranges and match columns by meaning before running the comparison.

## Compare the examples

1. Download [left.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/left.csv) and [right.csv](https://github.com/tokyo-rights-service/seere/blob/main/examples/right.csv) as raw files. Open both as UTF-8 with comma delimiters and headers on row 1. Wait for three rows on the left and four on the right. Clear any column filters.
2. Choose **Data → Compare totals**. Set **Left** to `left.csv` and **Right** to `right.csv`. Use **Swap** if the inputs are reversed.
3. Under **Group by**, use **+ Add** to make three key pairs. Leave **Treat as number** off for each key to preserve codes such as `01`.
4. Under **Metrics**, add the three remaining pairs. Select the methods shown below. **Sum** uses numbers automatically. Keep the tags as text for **Distinct count**.

| Left column in the file | Right column in the file | Use |
| --- | --- | --- |
| グループ | グループ番号 | Group key |
| 区分 | 分類 | Category key |
| 種別 | タイプ | Type key |
| 数量 | 個数 | **Sum** of units |
| 得点 | スコア | **Sum** of points |
| タグ | ラベル | **Distinct count** of tags |

Choose **Compare**. Each metric below shows left → right followed by **Difference** (right minus left).

| Combined key | Units | Points | Distinct tags |
| --- | --- | --- | --- |
| `01, a, x` | 5 → 8 (+3) | 120 → 120 (0) | 1 → 2 (+1) |
| `01, a, y` | 4 → 4 (0) | 80 → 70 (−10) | 1 → 1 (0) |

Select the first result and choose the **Right** button to inspect its three source rows. Their tags are `p`, `q` and `p`. The other group also contains `q`, so adding the two group counts would double-count that tag. To count tags across the file, use **Distinct count** on the original right tab.

## Read the status and row counts

**Totals match** means every chosen metric agrees. Check **Left rows** and **Right rows** separately because equal totals can come from different row counts. **Difference** means at least one metric differs.

**Left only** or **Right only** means a key occurs on just one side. The missing side appears as a dash and contributes zero to the difference. Check the status even when the difference is zero.

If comparison stops, check the side and first source row in the message. Blank keys, blanks in a sum column and failed numeric conversions block comparison. Distinct counts omit blanks. Review the [column filters](Working-with-columns.md) and the numeric settings for each pair, then run the comparison again.
