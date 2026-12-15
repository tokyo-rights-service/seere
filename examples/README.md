# Compare two small tables in seere

Open [left.csv](left.csv) and [right.csv](right.csv) as UTF-8, comma-separated files with headers in the first row. Use the first file as the left input. Keep all three keys as text so that `01` retains its leading zero.

Choose **Compare totals**. The sample files use Japanese column names in every interface language. Match the columns using the pairs below. Only the two sums need numeric columns.

| Left | Right | Use |
| --- | --- | --- |
| グループ | グループ番号 | Key 1 |
| 区分 | 分類 | Key 2 |
| 種別 | タイプ | Key 3 |
| 数量 | 個数 | Sum of units |
| 得点 | スコア | Sum of points |
| タグ | ラベル | Distinct tag count |

Group by the three keys together. Each cell below shows the left result, the right result, and the difference (right minus left).

| Key | Units | Points | Distinct tags |
| --- | --- | --- | --- |
| `01, a, x` | 5 → 8 (+3) | 120 → 120 (0) | 1 → 2 (+1) |
| `01, a, y` | 4 → 4 (0) | 80 → 70 (−10) | 1 → 1 (0) |

Across the whole file, both sides have two distinct tags, `p` and `q`. The right file contains `q` in both groups, so adding the two group counts would overcount it.

## A file containing two tables

Open [multiple-tables.tsv](multiple-tables.tsv) on its own. This fictional inventory report has two tables, each with eight records. **Table 1** has 239 units received and 109 dispatched. **Table 2** has 130 units counted. The first two lines and the control count on line 12 are available under **Metadata**. Choose **Full view** to inspect all 21 records, including the two headers. The product codes should keep their leading zeros.
