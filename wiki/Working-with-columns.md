# Working with columns

Select a column header or a cell to see that column's controls. Double-click a cell or press Enter in the grid to inspect its contents and source row.

## Keep identifiers as text

When import finishes, seere checks all rows. A column starts as **Number** if it contains at least one decimal number, every other value is numeric or empty, and all numbers fit a common 38-digit decimal precision. An optional sign and decimal point are allowed. For example, `-1.25` and `0.5` qualify. A padded code such as `00123`, a thousands separator, surrounding spaces or mixed text keeps the column in **Text** mode.

Use **Treat as number** to change the interpretation. Text mode distinguishes `00123` from `123`. Numeric mode treats them as equal for filtering and counting. The source values are preserved. Changing the type clears that column's filter, so check your active filters afterward.

## Filter and sort

1. Select a column and choose a condition. Text supports **Contains**, **Starts with** and **Ends with**. Numeric options include **At least** and **Less than**. Either type supports **Equals** and **Blank**.
2. Enter a value if needed. Select **Apply** or press Enter in the input field. During Japanese text conversion, Enter commits the conversion first. Press Enter again to apply.
3. Enter another condition on the same column and click **Add with OR**. For example, in `left.csv`, apply **Equals** with `x` on `種別` (type), then change the input to `y` and click **Add with OR**. The `数量` (units) total goes from 5 to 9. **Replace** or Enter replaces all conditions on the selected column.
4. Filters on different columns combine with AND. Choose **At least** and enter `3` for `数量` to keep rows with type `x` or `y` and a quantity of at least 3. The total becomes 7. Use **×** to remove one condition or **Clear column filters** to clear all column filters.
5. Choose **Data → Ascending** or **Data → Descending**. Hold Shift when adding another sort column. Choose **Original order** to clear sorting.

Use **First** and **Last** to reach the first and last pages. Enter a page number and select **Go** to jump to it. **Edit → Duplicate table** creates another view for trying a different filter.

## Read the footer and trace a value

**Sum** starts enabled for numeric columns. Clear it to hide a total. The footer covers **All rows** until you filter the table. It then covers **All matching rows** across every page.

- **Distinct count** shows **Distinct**, the number of different nonblank values. For `A`, `A`, a blank and `B`, the result is two distinct values and one blank.
- **Data → List values** opens a tab with one row per distinct value and its **Occurrences**. Select a row and choose **Matching rows** to see the records behind it.
- If forced numeric conversion fails, **Invalid** reports the count. Calculations exclude those values and the footer can show **Partial**. Filter on **Invalid** to inspect the affected rows before relying on a total.
