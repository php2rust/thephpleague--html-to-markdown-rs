# Differences from PHP

This is the complete list of the known differences between
`php2rs-thephpleague-html-to-markdown` and `league/html-to-markdown` 5.2.7. Each one has its
reason, and the test that fixes the behaviour of the port. "None" in the last column means that
no test covers the difference.

Review: tests and source compared with the PHP source on 2026-12-25. Approved by
the owner on 2026-12-26.

| No. | In PHP | In this port | Reason | Test |
|---|---|---|---|---|
| 1 | `loadHTML()` decodes a document with the charset of its `<meta>` element, for each charset that iconv knows | UTF-8 and ISO-8859-1 are decoded. For other charsets, `convert()` gives a `RuntimeException` when bytes that are not ASCII follow | The HTML parser of the compatibility tools has no iconv | None |
| 2 | With `suppress_errors` set to `false`, the parse errors of libxml become PHP warnings. `convert()` restores `libxml_use_internal_errors()` | The option has no effect | The parser does not report errors, and the libxml state exists only in PHP. The three `testLibxmlInternalErrors…` tests are `n/a` for this reason | None |
| 3 | A converter that implements `ConfigurationAwareInterface` shares the `Configuration` object of the environment | It gets a copy when it is added. It does not see later changes of the options, or the `__INTERNAL_…` options that PHP sets during a conversion | A shared object that can change needs a lock in Rust | None |
| 4 | When a converter calls `setFinalMarkdown()`, the node is replaced early and the conversion fails with "Cannot setFinalMarkdown() on a node without a parent" | The call has no effect | The engine owns the tree. The return value of `convert()` is the Markdown of the node | None |
| 5 | An error handler can throw an exception for the deprecated options `bold_style` and `italic_style`, and the exception reaches the caller | The error handler is called, but its exception is dropped | Setting an option returns no `Result`, which keeps the constructors simple | None |
| 6 | `FILTER_VALIDATE_EMAIL` refuses some valid addresses that have a long run of quoted strings, because the regular expression reaches a limit | These addresses are valid, so the link becomes `<address>` | The port has no regular expression here, and thus no limit | None |
| 7 | The command `html-to-markdown` reads a terminal without a wait. Text that is typed before the command starts is converted | A terminal counts as no input, so the command shows its help | The standard library of Rust has no read without a wait | None |
| 8 | When the command cannot read a file, or the conversion fails, the message has the path of the script, a line number and, for an exception, a stack trace | The message has only the text, and for a file it has the text of the operating system | There is no PHP script to name | `bin_test.rs::other_cases` |
