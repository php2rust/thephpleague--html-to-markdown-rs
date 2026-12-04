<?php
// league/html-to-markdown vectors (crates/html-to-markdown/tests/data/html_to_markdown.json):
//
// - "converter": every assertHtmlGivesMarkdown() call of
//   tests/HtmlConverterTest.php, run on the pinned checkout: the HTML, the
//   options, the converters the test adds, the expected Markdown and what
//   HtmlConverter::convert() returned (or the exception as
//   "Class: message").
//
// Strings are base64.
// Output: crates/html-to-markdown/tests/data/html_to_markdown.json
// (scripts/record.sh).

namespace {
spl_autoload_register(function (string $class): void {
    $prefix = 'League\\HTMLToMarkdown\\';
    if (str_starts_with($class, $prefix)) {
        $file = '/work/upstream/league/html-to-markdown/src/'.str_replace('\\', '/', substr($class, strlen($prefix))).'.php';
        if (is_file($file)) {
            require $file;
        }
    }
});
}

// PHPUnit's TestCase, as much of it as HtmlConverterTest uses.
namespace PHPUnit\Framework {
class TestCase
{
    public function assertSame($expected, $actual): void
    {
    }

    public function assertEquals($expected, $actual): void
    {
    }
}
}

namespace League\HTMLToMarkdown\Test {
// HtmlConverterTest with its private helper made overridable.
$source = file_get_contents('/work/upstream/league/html-to-markdown/tests/HtmlConverterTest.php');
$source = str_replace(['private function assertHtmlGivesMarkdown', 'declare(strict_types=1);'], ['protected function assertHtmlGivesMarkdown', ''], $source);
eval('?>'.$source);

final class RecordingHtmlConverterTest extends HtmlConverterTest
{
    public array $records = [];
    public string $test = '';

    protected function assertHtmlGivesMarkdown(string $html, string $expectedMarkdown, array $options = [], array $converters = []): void
    {
        $record = [
            'test' => $this->test,
            'html' => base64_encode($html),
            'options' => \typed($options),
            'converters' => array_map(fn ($c) => $c::class, $converters),
            'expected' => base64_encode($expectedMarkdown),
        ];
        try {
            $markdown = new \League\HTMLToMarkdown\HtmlConverter($options);
            foreach ($converters as $converter) {
                $markdown->getEnvironment()->addConverter($converter);
            }
            $record['output'] = base64_encode($markdown->convert($html));
        } catch (\Throwable $e) {
            $record['error'] = base64_encode(sprintf('%s: %s', $e::class, $e->getMessage()));
        }
        $this->records[] = $record;
    }
}
}

namespace {
// A value as a typed tree: ["n"], ["b", bool], ["i", int], ["f", repr],
// ["s", base64], ["a", [[key, value], ...]] with int keys or ["s", base64]
// keys, ["o", class] for an object.
function typed($value)
{
    if (null === $value) {
        return ['n'];
    }
    if (is_bool($value)) {
        return ['b', $value];
    }
    if (is_int($value)) {
        return ['i', $value];
    }
    if (is_float($value)) {
        return ['f', var_export($value, true)];
    }
    if (is_string($value)) {
        return ['s', base64_encode($value)];
    }
    if (is_array($value)) {
        $pairs = [];
        foreach ($value as $k => $v) {
            $pairs[] = [is_int($k) ? $k : ['s', base64_encode($k)], typed($v)];
        }

        return ['a', $pairs];
    }

    return ['o', get_debug_type($value)];
}

$out = ['converter' => []];

// league/html-to-markdown's HtmlConverterTest
$test = new League\HTMLToMarkdown\Test\RecordingHtmlConverterTest();
foreach (get_class_methods($test) as $method) {
    if (str_starts_with($method, 'test')) {
        $test->test = $method;
        $test->$method();
    }
}
$out['converter'] = $test->records;

echo json_encode($out, \JSON_UNESCAPED_SLASHES | \JSON_PRETTY_PRINT | \JSON_THROW_ON_ERROR), "\n";
}
