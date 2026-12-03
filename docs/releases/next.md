## Not yet released

- Fixed: pasting a **Copy** into Excel could drop zeros (12.50 became 12.5). Unformatted numbers like that now paste as text, and formatted numbers carry their format.
- Fixed: Insert copied columns could put the wrong column title, width and format on the data when a hidden column was inside the copy. Copying whole rows with a column hidden and then inserting (or pasting) them also moved every later value one column to the left; the values now stay in their own columns. If you used either in 0.8.0, check those titles and rows.
- Fixed (security): **Export to Markdown** passed cell text through as live HTML and links, so a file from someone else could carry a script into a published page. Cells are now written as plain text, and Markdown import reads them back unchanged.
- **Please check your data (day-first dates):** in 0.8.0 and earlier, date display formats read every date month first, even in a column set to Date (day first), so **Format > Write the display format into the cells** could save some dates the wrong way round (03/12/2026, meaning 3 December, written as 12 March). If you used it on such a column, check those files. Fixed: the column's day order is now used on screen and when writing, and a date that only reads the other way round is left as typed and counted in the message.

- Changed: **Write the display format into the cells** now asks first when a custom code would hide or replace values (such as a code that drops the minus sign).
- Changed: **Write the display format into the cells** with a Date format now changes only what the grid shows formatted. Dates such as "Mar 3, 2026" or with 2-digit years are left as typed (**Clean > Dates** converts them), and the message says so, as it does when a time was not written.
- Fixed: converting or importing JSON, XML, HTML or spreadsheets could write rows shorter than the title row, and other programs could skip an all-empty row. Every row now has every column.
