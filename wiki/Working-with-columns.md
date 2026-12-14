# Working with columns

Select a column header or a cell to see that column's controls. Double-click a cell or press Enter in the grid to inspect its contents and source row.

## Keep identifiers as text

When import finishes, seere checks all rows. A column starts as **数字** (Number) if it contains at least one decimal number, every other value is numeric or empty, and all numbers fit a common 38-digit decimal precision. An optional sign and decimal point are allowed. For example, `-1.25` and `0.5` qualify. A padded code such as `00123`, a thousands separator, surrounding spaces or mixed text keeps the column in **文字** (Text) mode.

Use **数字とする** (Treat as numeric) to change the interpretation. Text mode distinguishes `00123` from `123`. Numeric mode treats them as equal for filtering and counting. The source values are preserved. Changing the type clears that column's filter, so check your active filters afterward.

## Filter and sort

1. Select a column and choose a condition. Text supports **含む** (contains), **前方一致** (starts with) and **後方一致** (ends with). Numeric options include **以上** (at least) and **未満** (less than). Either type supports **一致** (equals) and **空欄** (blank).
2. Enter a value if needed. Select **適用** (Apply) or press Enter in the input field. During Japanese text conversion, Enter commits the conversion first. Press Enter again to apply.
3. Enter another condition on the same column and click **ORで追加** (Add with OR). For example, in `left.csv`, apply **一致** with `x` on **種別**, then change the input to `y` and click **ORで追加**. The **数量** total goes from 5 to 9. **置き換え** (Replace) or Enter replaces all conditions on the selected column.
4. Filters on different columns combine with AND. Adding **数量** **以上** `3` to the example keeps rows with type `x` or `y` and a quantity of at least 3. The total becomes 7. Use **×** to remove one condition or **列条件を解除** to clear all column filters.
5. Choose **昇順** (ascending) or **降順** (descending). Hold Shift when adding another sort column. **元の順序** restores the original order.

Use **先頭** and **末尾** to reach the first and last pages. Enter a page number and select **移動** to jump to it. **タブを複製** creates another view for trying a different filter.

## Read the footer and trace a value

**合計** (Sum) starts enabled for numeric columns. Clear it to hide a total. **全件** means all rows. **抽出した全行** means all rows matching the filters, including other pages.

- **ユニーク件数** (Distinct count) shows **種類**, the number of different nonblank values. For `A`, `A`, a blank and `B`, the result is two distinct values and one blank.
- **値の一覧** (List values) opens a tab with one row per distinct value and its **出現件数** (frequency). Select a row and choose **該当行** to see the records behind it.
- If forced numeric conversion fails, **変換失敗** reports the count. Calculations exclude those values and the footer can show **参考値** (provisional result). Filter on **変換失敗** to inspect the affected rows before relying on a total.
