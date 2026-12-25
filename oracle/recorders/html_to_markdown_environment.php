<?php
// league/html-to-markdown environment vectors
// (crates/html-to-markdown/tests/data/environment.json):
//
// HtmlConverter::convert() with environments of one's own: an empty one with
// some of the package's converters, the default one without HtmlConverter's
// default options, and options changed with merge(), replace() and
// setOptions(), and the deprecations this raises. Each converter converts all documents, one after the other.
//
// Strings are base64; options are typed() trees as in html_to_markdown.php.
// Output: crates/html-to-markdown/tests/data/environment.json
// (scripts/record.sh).

use League\HTMLToMarkdown\Environment;
use League\HTMLToMarkdown\HtmlConverter;

$upstream = dirname(__DIR__, 2).'/upstream/league/html-to-markdown/src/';
spl_autoload_register(function (string $class) use ($upstream): void {
    $prefix = 'League\\HTMLToMarkdown\\';
    if (str_starts_with($class, $prefix)) {
        require $upstream.str_replace('\\', '/', substr($class, strlen($prefix))).'.php';
    }
});

// Environments without the option suppress_errors would write each parse error
// of libxml.
libxml_use_internal_errors(true);

function typed(mixed $value): array
{
    return match (true) {
        null === $value => ['n'],
        is_bool($value) => ['b', $value],
        is_int($value) => ['i', $value],
        is_string($value) => ['s', base64_encode($value)],
        is_array($value) => ['a', array_map(
            fn ($k, $v) => [is_int($k) ? $k : ['s', base64_encode($k)], typed($v)],
            array_keys($value),
            $value,
        )],
    };
}

$html = [
    '<h3>Test</h3>',
    '<h1>One</h1><h2>Two</h2><p>a *b* <b>bold</b> and <em>em</em><br>next &amp; &lt;x&gt;</p><hr><p>end</p>',
    'plain # text | with_marks',
    '<ul><li>one</li><li>two<ol><li>x</li><li>y</li></ol></li></ul><p>after</p>',
    '<blockquote><p>quoted</p><p>more</p></blockquote>text',
    '<div>in <span class="a&quot;b">div</span></div><p>p</p>',
    '<pre><code class="language-php">$a = "&lt;b&gt;";
$b;</code></pre><p>and <code>in`line</code></p>',
    '<p><a href="https://example.com/">https://example.com/</a> <a href="/x" title="t">x</a> <a name="n">none</a></p>',
    '<p><img src="a.png" alt="alt" title="t"></p>',
    '<table><caption>cap</caption><tr><th align="right">A</th><th>B</th></tr><tr><td>1|2</td><td><b>2</b></td></tr></table><p>x</p>',
    '<!-- comment --><p>with <!-- inner --> comments</p>',
    "<p>spaces   and\n lines</p>\n\n<p> x </p>",
    '<style>a > b { }</style><p>x</p>',
    '<p>unclosed <i>tags</p><li>stray</li><tr><td>row</td></tr>',
    '',
];

$all = ['Blockquote', 'Code', 'Comment', 'Div', 'Emphasis', 'HardBreak', 'Header', 'HorizontalRule', 'Image', 'Link', 'ListBlock', 'ListItem', 'Paragraph', 'Preformatted', 'Text'];
$cases = [];
$add = function (string $name, string $environment, array $converters = [], array $options = [], string $change = 'none', array $more = []) use (&$cases): void {
    $cases[] = [$name, $environment, $converters, $options, $change, $more];
};
$add('empty', 'empty');
$add('empty strip_tags', 'empty', [], ['strip_tags' => true]);
$add('empty remove_nodes', 'empty', [], ['remove_nodes' => 'p h1']);
foreach ([...$all, 'Table', 'Default'] as $one) {
    $add("only $one", 'empty', [$one]);
    $add("only $one and Text", 'empty', ['Text', $one]);
    $add("only $one, strip_tags", 'empty', [$one], ['strip_tags' => true]);
}
$add('all but Text', 'empty', array_values(array_diff($all, ['Text'])));
$add('all but Paragraph', 'empty', array_values(array_diff($all, ['Paragraph'])));
$add('all but Div, with Table', 'empty', [...array_values(array_diff($all, ['Div'])), 'Table']);
$add('default', 'default');
$add('default with Table', 'default', ['Table']);
$add('default with Table and options', 'default', ['Table'], ['table_pipe_escape' => '&#124;', 'table_caption_side' => 'bottom', 'preserve_comments' => true]);
$add('default header_style', 'default', [], ['header_style' => 'atx', 'list_item_style' => '*', 'hard_break' => true]);
$add('default null options', 'default', ['Table'], ['bold_style' => null, 'italic_style' => null, 'header_style' => null, 'use_autolinks' => null]);
$add('options', 'options');
$add('options merge', 'options', [], ['bold_style' => '__'], 'merge', ['italic_style' => '_', 'preserve_comments' => ['comment']]);
$add('options replace', 'options', ['Table'], ['bold_style' => '__'], 'replace', ['italic_style' => '_']);
$add('options setOptions', 'options', [], ['bold_style' => '__'], 'setOptions', ['strip_tags' => true, 'header_style' => 'atx']);

$deprecations = [];
set_error_handler(function (int $level, string $message) use (&$deprecations): bool {
    $deprecations[] = $message;

    return true;
}, \E_USER_DEPRECATED);

$records = [];
foreach ($cases as [$name, $environment, $converters, $options, $change, $more]) {
    $deprecations = [];
    $env = match ($environment) {
        'empty' => new Environment($options),
        'default' => Environment::createDefaultEnvironment($options),
        'options' => (new HtmlConverter($options))->getEnvironment(),
    };
    foreach ($converters as $converter) {
        $class = 'League\\HTMLToMarkdown\\Converter\\'.$converter.'Converter';
        $env->addConverter(new $class());
    }
    $converter = new HtmlConverter($env);
    match ($change) {
        'none' => null,
        'merge' => $env->getConfig()->merge($more),
        'replace' => $env->getConfig()->replace($more),
        'setOptions' => $converter->setOptions($more),
    };
    $config = $env->getConfig()->getOption();
    $output = [];
    foreach ($html as $document) {
        try {
            $output[] = base64_encode($converter->convert($document));
        } catch (\Throwable $e) {
            $output[] = base64_encode(sprintf('%s: %s', $e::class, $e->getMessage()));
        }
    }
    $records[] = [
        'name' => $name,
        'environment' => $environment,
        'converters' => $converters,
        'options' => typed($options),
        'change' => $change,
        'more' => typed($more),
        'config' => typed($config),
        'deprecations' => $deprecations,
        'output' => $output,
    ];
}

echo json_encode(['html' => array_map(base64_encode(...), $html), 'cases' => $records], \JSON_UNESCAPED_SLASHES | \JSON_PRETTY_PRINT | \JSON_THROW_ON_ERROR), "\n";
