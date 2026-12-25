<?php
// league/html-to-markdown with deeply nested HTML
// (crates/html-to-markdown/tests/data/depth.json):
//
// HtmlConverter::convert() of documents with 100 to 100,000 open elements.
// libxml 2.9.14 refuses an element below more than 256 open elements and
// reads nothing after it, so the Markdown of 100,000 open elements is the
// Markdown of 256.
//
// A document is str_repeat($open, $count) . $inside . str_repeat($close,
// $count); the test builds it by the same rule. The Markdown is base64.
// Output: crates/html-to-markdown/tests/data/depth.json (scripts/record.sh).

use League\HTMLToMarkdown\HtmlConverter;

$upstream = dirname(__DIR__, 2).'/upstream/league/html-to-markdown/src/';
spl_autoload_register(function (string $class) use ($upstream): void {
    $prefix = 'League\\HTMLToMarkdown\\';
    if (str_starts_with($class, $prefix)) {
        $file = $upstream.str_replace('\\', '/', substr($class, strlen($prefix))).'.php';
        if (is_file($file)) {
            require $file;
        }
    }
});

// name => [open, inside, close]
$documents = [
    'div' => ['<div>', 'x', '</div>'],
    'blockquote' => ['<blockquote>', 'x', '</blockquote>'],
    'ul li' => ['<ul><li>', 'x', '</li></ul>'],
    'ol li' => ['<ol><li>', 'x', '</li></ol>'],
    'b' => ['<b>', 'x', '</b>'],
    'em not closed' => ['<em>x', '', ''],
    'span in a link' => ['<a href="u"><span>', 'x', '</span></a>'],
    'pre' => ['<pre>', 'x', '</pre>'],
    'table' => ['<table><tr><td>', 'x', '</td></tr></table>'],
];
$counts = [100, 127, 128, 255, 256, 1000, 100000];

$cases = [];
foreach ($documents as $name => [$open, $inside, $close]) {
    foreach ($counts as $count) {
        $converter = new HtmlConverter();
        $markdown = $converter->convert(str_repeat($open, $count).$inside.str_repeat($close, $count));
        $cases[] = [
            'name' => $name,
            'open' => $open,
            'inside' => $inside,
            'close' => $close,
            'count' => $count,
            'markdown' => base64_encode($markdown),
        ];
    }
}

echo json_encode(['libxml' => LIBXML_DOTTED_VERSION, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
