# Differences from PHP

This is the complete list of the known differences between
`php2rs-thephpleague-html-to-markdown` and `league/html-to-markdown` 5.2.8. Each one has its
reason, and the test that fixes the behaviour of the port. "None" in the last column means that
no test covers the difference.

Review: tests and source compared with the PHP source on 2026-12-25. Approved by
the owner on 2026-12-26. Compared again for 5.2.8 on 2026-12-28: No. 1 became smaller, and
No. 9 to 11 are new. The owner has not approved No. 9 to 11 yet.

| No. | In PHP | In this port | Reason | Test |
|---|---|---|---|---|
| 1 | `loadHTML()` decodes a document with the charset of its `<meta>` element, for each charset that browsers support | The port does the same, with `encoding_rs`. In windows-1258 (Vietnamese) the combining marks stay separate, and some vendor characters of the East Asian charsets differ ([the list](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/dom-html.md)) | PHP uses the tables of iconv, and `encoding_rs` uses the tables of the browsers | None |
| 2 | With `suppress_errors` set to `false`, the parse errors of libxml become PHP warnings. `convert()` restores `libxml_use_internal_errors()` | The option has no effect | The parser does not report errors, and the libxml state exists only in PHP. The three `testLibxmlInternalErrors…` tests are `n/a` for this reason | None |
| 3 | A converter that implements `ConfigurationAwareInterface` shares the `Configuration` object of the environment | It gets a copy when it is added. It does not see later changes of the options, or the `__INTERNAL_…` options that PHP sets during a conversion | A shared object that can change needs a lock in Rust | None |
| 4 | When a converter calls `setFinalMarkdown()`, the node is replaced early and the conversion fails with "Cannot setFinalMarkdown() on a node without a parent" | The call has no effect | The engine owns the tree. The return value of `convert()` is the Markdown of the node | None |
| 5 | An error handler can throw an exception for the deprecated options `bold_style` and `italic_style`, and the exception reaches the caller | The error handler is called, but its exception is dropped | Setting an option returns no `Result`, which keeps the constructors simple | None |
| 6 | `FILTER_VALIDATE_EMAIL` refuses some valid addresses that have a long run of quoted strings, because the regular expression reaches a limit | These addresses are valid, so the link becomes `<address>` | The port has no regular expression here, and thus no limit | None |
| 7 | The command `html-to-markdown` reads a terminal without a wait. Text that is typed before the command starts is converted | A terminal counts as no input, so the command shows its help | The standard library of Rust has no read without a wait | None |
| 8 | When the command cannot read a file, or the conversion fails, the message has the path of the script, a line number and, for an exception, a stack trace | The message has only the text, and for a file it has the text of the operating system | There is no PHP script to name | `bin_test.rs::other_cases` |
| 9 | A converter can call `convert()` of the `HtmlConverter` that it was added to. The inner conversion knows its place in the outer document | This is not possible, because `convert()` takes `&mut self`. A converter can use a second `HtmlConverter` | Rust does not permit a second change of an object that is in use ([issue 13](https://github.com/php2rust/thephpleague--html-to-markdown-rs/issues/13)). Five tests of HtmlConverterTest are `n/a` for this reason | None |
| 10 | A converter can extend a converter of the package, such as `DivConverter` | `ConverterInterface::extends()` gives the converter of the package. The conversion then handles the output in the same way | Rust has no classes to extend | `html_converter_test.rs::testCodeInsideOfAnExtendedDivConverter` |
| 11 | A converter can return invalid UTF-8, and the output contains it | This is not possible | A converter returns a `String`. One test of HtmlConverterTest is `n/a` for this reason | None |
