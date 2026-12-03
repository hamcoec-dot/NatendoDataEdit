## Not yet released

- Fixed (security): **Export to Markdown** passed cell text through as live HTML and links, so a file from someone else could carry a script into a published page. Cells are now written as plain text, and Markdown import reads them back unchanged.
