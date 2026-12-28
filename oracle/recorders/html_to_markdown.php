<?php
// league/html-to-markdown vectors (crates/html-to-markdown/tests/data/html_to_markdown.json):
//
// - "converter": every HtmlConverter::convert() call of
//   tests/HtmlConverterTest.php, run on the pinned checkout with each data
//   set of its providers: the HTML, the options, whether the environment has
//   the default converters, the converters added to it and what convert()
//   returned (or the exception as "Class: message"). A test that fails in PHP
//   stops the recording.
//
// Left out: HTML over 20,000 bytes (provideManySiblings, ported by hand), and
// environments with a converter that uses the HtmlConverter itself.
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
    private static function check(bool $passes, $expected, $actual): void
    {
        if (!$passes) {
            throw new \LogicException('PHP fails its own test: '.var_export([$expected, $actual], true));
        }
    }

    public function assertSame($expected, $actual): void
    {
        self::check($expected === $actual, $expected, $actual);
    }

    public function assertEquals($expected, $actual): void
    {
        self::check($expected == $actual, $expected, $actual);
    }

    public function assertTrue($actual): void
    {
        self::check(true === $actual, true, $actual);
    }

    public function assertFalse($actual): void
    {
        self::check(false === $actual, false, $actual);
    }

    public function assertLessThan($maximum, $actual): void
    {
        self::check($actual < $maximum, $maximum, $actual);
    }

    public function assertStringContainsString(string $needle, string $haystack): void
    {
        self::check(str_contains($haystack, $needle), $needle, $haystack);
    }

    public function assertStringNotContainsString(string $needle, string $haystack): void
    {
        self::check(!str_contains($haystack, $needle), $needle, $haystack);
    }

    public function assertStringEndsWith(string $suffix, string $string): void
    {
        self::check(str_ends_with($string, $suffix), $suffix, $string);
    }

    public function assertContains($needle, array $haystack): void
    {
        self::check(in_array($needle, $haystack, true), $needle, $haystack);
    }

    public function assertIsString($actual): void
    {
        self::check(is_string($actual), 'a string', $actual);
    }

    public function fail(): never
    {
        throw new \LogicException('PHP fails its own test');
    }

    public function __call(string $name, array $arguments): void
    {
        throw new \LogicException("The recorder has no $name()");
    }
}
}

namespace League\HTMLToMarkdown\Test {
final class RecordingHtmlConverter extends \League\HTMLToMarkdown\HtmlConverter
{
    public static array $records = [];
    public static string $test = '';
    private ?array $constructed = null;

    public function __construct($options = [])
    {
        parent::__construct($options);
        if (\is_array($options)) {
            $this->constructed = $this->options();
            $this->given = $options;
        }
    }

    private array $given = [];

    // The options, without those which a conversion sets.
    private function options(): array
    {
        $options = (new \ReflectionProperty(\League\HTMLToMarkdown\Configuration::class, 'config'))->getValue($this->getConfig());

        return array_filter($options, fn ($key) => !str_starts_with($key, '__INTERNAL_'), \ARRAY_FILTER_USE_KEY);
    }

    // The converters of an environment, by tag.
    private static function converters(\League\HTMLToMarkdown\Environment $environment): array
    {
        return (new \ReflectionProperty($environment, 'converters'))->getValue($environment);
    }

    // What a converter of the tests does, or null when it cannot be recorded.
    private static function describe(object $converter): ?array
    {
        $class = new \ReflectionClass($converter);
        if (!$class->isAnonymous()) {
            return ['built_in' => $class->getShortName()];
        }
        $custom = ['custom' => $converter->getSupportedTags()];
        $method = $class->getMethod('convert');
        if ($method->class !== $class->name) {
            return $custom + ['extends' => (new \ReflectionClass($method->class))->getShortName()];
        }
        $body = implode('', \array_slice(explode("\n", self::$source), $method->getStartLine(), $method->getEndLine() - $method->getStartLine()));
        $body = trim($body, "{} \t\n");

        return match (true) {
            str_starts_with($body, 'return $this->output;') => $custom + ['returns' => base64_encode((new \ReflectionProperty($converter, 'output'))->getValue($converter))],
            str_starts_with($body, "return '\\\\';") => $custom + ['returns' => base64_encode('\\')],
            str_starts_with($body, "return '__' . \$element->getValue() . '__';") => $custom + ['wraps_in' => base64_encode('__')],
            str_starts_with($body, "return '`' . \$element->getValue() . '`';") => $custom + ['wraps_in' => base64_encode('`')],
            str_starts_with($body, 'return \trim($element->getValue());') => $custom + ['trims' => true],
            str_starts_with($body, "throw new \RuntimeException('Failed');") => $custom + ['throws' => base64_encode('Failed')],
            $class->hasProperty('converter') => null,
            default => throw new \LogicException("The recorder does not know this converter: $body"),
        };
    }

    // [whether the default converters are there, the others], or null.
    private function environment(): ?array
    {
        $converters = self::converters($this->getEnvironment());
        $defaults = array_map(fn ($c) => $c::class, self::converters(\League\HTMLToMarkdown\Environment::createDefaultEnvironment()));
        $has_defaults = [] === array_diff_key($defaults, $converters);
        $added = [];
        foreach ($converters as $tag => $converter) {
            if ($has_defaults ? ($defaults[$tag] ?? null) === $converter::class : '_default' === $tag) {
                continue;
            }
            $description = self::describe($converter);
            if (null === $description) {
                return null;
            }
            $added[spl_object_id($converter)] = $description;
        }

        return ['has_default_converters' => $has_defaults, 'converters' => array_values($added)];
    }

    public static string $source = '';

    public function convert(string $html): string
    {
        $options = null !== $this->constructed && $this->constructed == $this->options() ? $this->given : $this->options();
        $environment = $this->environment();
        $record = ['test' => self::$test, 'html' => base64_encode($html), 'options' => \typed($options)] + ($environment ?? []);
        $is_recorded = \strlen($html) <= 20000 && null !== $environment;
        try {
            $markdown = parent::convert($html);
            $record['output'] = base64_encode($markdown);

            return $markdown;
        } catch (\Throwable $e) {
            $record['error'] = base64_encode(sprintf('%s: %s', $e::class, $e->getMessage()));
            throw $e;
        } finally {
            if ($is_recorded) {
                self::$records[] = $record;
            }
        }
    }
}

// HtmlConverterTest with the recording converter.
$source = file_get_contents('/work/upstream/league/html-to-markdown/tests/HtmlConverterTest.php');
$source = str_replace(['new HtmlConverter(', 'declare(strict_types=1);'], ['new RecordingHtmlConverter(', ''], $source);
RecordingHtmlConverter::$source = $source;
eval('?>'.$source);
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

// league/html-to-markdown's HtmlConverterTest
$class = new ReflectionClass(League\HTMLToMarkdown\Test\HtmlConverterTest::class);
foreach ($class->getMethods() as $method) {
    // These need PHPUnit's stubs. The first is ported by hand, and the output
    // of a converter in the port cannot be invalid UTF-8, as in the second.
    if (!str_starts_with($method->name, 'test') || \in_array($method->name, ['testLeadingNewlineAtTheStartOfACustomTextElement', 'testBreaksInEmphasisWithInvalidOutputOfOtherConverters'], true)) {
        continue;
    }
    League\HTMLToMarkdown\Test\RecordingHtmlConverter::$test = $method->name;
    preg_match('/@dataProvider (\w+)/', $method->getDocComment() ?: '', $provider);
    foreach ($provider ? [$class->name, $provider[1]]() : [[]] as $arguments) {
        $method->invoke($class->newInstance(), ...array_values($arguments));
    }
}
$out = ['converter' => League\HTMLToMarkdown\Test\RecordingHtmlConverter::$records];

echo json_encode($out, \JSON_UNESCAPED_SLASHES | \JSON_PRETTY_PRINT | \JSON_THROW_ON_ERROR), "\n";
}
