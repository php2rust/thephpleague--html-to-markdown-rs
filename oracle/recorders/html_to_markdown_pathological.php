<?php
// league/html-to-markdown's pathological cases
// (crates/html-to-markdown/tests/data/pathological.json):
//
// HtmlConverter::convert() of each case of tests/pathological/test.php, at
// the second of its three sizes: the options, the converter which is
// added, and the SHA-1 of the HTML and of the Markdown. The test builds the
// HTML by the same rule.
// Output: crates/html-to-markdown/tests/data/pathological.json
// (scripts/record.sh).

use League\HTMLToMarkdown\Converter\CodeConverter;
use League\HTMLToMarkdown\Converter\ConverterInterface;
use League\HTMLToMarkdown\Converter\StrikethroughConverter;
use League\HTMLToMarkdown\Converter\TableConverter;
use League\HTMLToMarkdown\ElementInterface;
use League\HTMLToMarkdown\HtmlConverter;

ini_set('memory_limit', '1G');
$upstream = dirname(__DIR__, 2).'/upstream/league/html-to-markdown/';
spl_autoload_register(function (string $class) use ($upstream): void {
    $prefix = 'League\\HTMLToMarkdown\\';
    if (str_starts_with($class, $prefix)) {
        $file = $upstream.'src/'.str_replace('\\', '/', substr($class, strlen($prefix))).'.php';
        if (is_file($file)) {
            require $file;
        }
    }
});

// The $cases of the upstream script, without what runs them.
$source = file_get_contents($upstream.'tests/pathological/test.php');
$start = strpos($source, '$cases = [');
$end = strpos($source, "\n];\n", $start);
if (false === $start || false === $end) {
    throw new LogicException('The upstream script has no $cases');
}
eval(substr($source, $start, $end - $start + 4));

$records = [];
foreach ($cases as $name => $case) {
    $size = $case['sizes'][1];
    $html = $case['input']($size);
    $converter = new HtmlConverter($case['options'] ?? []);
    $added = match ($case['extension'] ?? null) {
        'table' => new TableConverter(),
        'strikethrough' => new StrikethroughConverter(),
        // As in tests/pathological/convert.php
        'wrapped-code' => new class implements ConverterInterface {
            public function convert(ElementInterface $element): string
            {
                return (new CodeConverter())->convert($element);
            }

            public function getSupportedTags(): array
            {
                return ['code'];
            }
        },
        null => null,
    };
    if (null !== $added) {
        $converter->getEnvironment()->addConverter($added);
    }
    $markdown = $converter->convert($html);
    if (isset($case['expected']) && trim($case['expected']($size)) !== trim($markdown)) {
        throw new LogicException("PHP fails its own case: $name");
    }
    $records[] = [
        'name' => $name,
        'size' => $size,
        'options' => (object) ($case['options'] ?? []),
        'extension' => $case['extension'] ?? null,
        'html' => sha1($html),
        'markdown' => sha1($markdown),
    ];
}

echo json_encode(['cases' => $records], \JSON_UNESCAPED_SLASHES | \JSON_PRETTY_PRINT | \JSON_THROW_ON_ERROR), "\n";
