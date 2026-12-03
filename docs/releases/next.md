## Not yet released

- **Please check your data (day-first dates):** in 0.8.0 and earlier, date display formats read every date month first, even in a column set to Date (day first), so **Format > Write the display format into the cells** could save some dates the wrong way round (03/12/2026, meaning 3 December, written as 12 March). If you used it on such a column, check those files. Fixed: the column's day order is now used on screen and when writing, and a date that only reads the other way round is left as typed and counted in the message.

- Changed: **Write the display format into the cells** now asks first when a custom code would hide or replace values (such as a code that drops the minus sign).
- Changed: **Write the display format into the cells** with a Date format now changes only what the grid shows formatted. Dates such as "Mar 3, 2026" or with 2-digit years are left as typed (**Clean > Dates** converts them), and the message says so, as it does when a time was not written.
