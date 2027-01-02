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

    public function assertCount(int $count, array $actual): void
    {
        self::check($count === \count($actual), $count, $actual);
    }

    // Only the converters of the tests are stubs here.
    public function createStub(string $class): \League\HTMLToMarkdown\Converter\ConverterInterface
    {
        return new \League\HTMLToMarkdown\Test\StubConverter();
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
final class StubConverter implements \League\HTMLToMarkdown\Converter\ConverterInterface
{
    private array $tags = [];
    private \Closure $convert;
    private string $method = '';

    public function method(string $name): self
    {
        $this->method = $name;

        return $this;
    }

    public function willReturn($value): void
    {
        if ('getSupportedTags' === $this->method) {
            $this->tags = $value;
        } else {
            $this->convert = fn () => $value;
        }
    }

    public function willReturnCallback(\Closure $convert): void
    {
        $this->convert = $convert;
    }

    public function convert(\League\HTMLToMarkdown\ElementInterface $element): string
    {
        return ($this->convert)($element);
    }

    public function getSupportedTags(): array
    {
        return $this->tags;
    }

    public function describe(): array
    {
        $output = $this->convert(new \League\HTMLToMarkdown\Element(new \DOMText('value')));
        $around = explode('value', $output);

        return ['custom' => $this->tags] + (1 === \count($around) ? ['returns' => base64_encode($output)] : ['wraps_in' => array_map('base64_encode', $around)]);
    }
}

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
        if ($converter instanceof StubConverter) {
            return $converter->describe();
        }
        $class = new \ReflectionClass($converter);
        if (!$class->isAnonymous()) {
            return ['built_in' => $class->getShortName()];
        }
        // The port has no class to extend, so it cannot have another getNormTag()
        // or run a converter of the package by itself.
        if ($class->hasProperty('converter') || $class->hasMethod('getNormTag') && $class->getMethod('getNormTag')->class === $class->name) {
            return null;
        }
        // setFinalMarkdown() has no effect in a pre-converter of the port
        if ($class->hasMethod('preConvert') && $class->getMethod('preConvert')->class === $class->name) {
            return null;
        }
        $custom = ['custom' => array_values($converter->getSupportedTags())];
        for ($parent = $class->getParentClass(); $parent; $parent = $parent->getParentClass()) {
            if (str_starts_with($parent->name, 'League\\HTMLToMarkdown\\Converter\\')) {
                $custom['extends'] = $parent->getShortName();
                break;
            }
        }
        $method = $class->getMethod('convert');
        if ($method->class !== $class->name) {
            return $custom;
        }
        $body = implode('', \array_slice(explode("\n", self::$source), $method->getStartLine(), $method->getEndLine() - $method->getStartLine()));
        $body = preg_replace('~\s+~', ' ', trim($body, "{} \t\n"));
        if (str_contains($body, '(new ') || str_contains($body, 'new DefaultConverter()')) {
            return null;
        }

        return $custom + match (true) {
            str_starts_with($body, 'return $this->output;') => ['returns' => base64_encode((new \ReflectionProperty($converter, 'output'))->getValue($converter))],
            1 === preg_match('~^return (\'[^\'$]*\'|"(?:[^"$\\\\]|\\\\.)*");$~', $body) => ['returns' => base64_encode(eval($body))],
            1 === preg_match("~^return '([^']+)' \\. \\\$element->getValue\\(\\) \\. '([^']+)';$~", $body, $m) => ['wraps_in' => [base64_encode($m[1]), base64_encode($m[2])]],
            str_starts_with($body, 'return \trim($element->getValue());') => ['trims' => true],
            str_starts_with($body, "throw new \RuntimeException('Failed');") => ['throws' => base64_encode('Failed')],
            // The test has the same one by this name
            isset(self::BEHAVIOURS[$body]) => ['behaviour' => self::BEHAVIOURS[$body]],
            default => throw new \LogicException("The recorder does not know this converter: $body"),
        };
    }

    private const BEHAVIOURS = [
        'return $element->getValue();' => 'value',
        "return \$element->getAttribute('style') === '' ? parent::convert(\$element) : \$element->getValue();" => 'value of a styled one',
        "return \$this->isRemoved() ? '' : \$this->getStyle() . \$element->getValue() . \$this->getStyle();" => 'in equals signs',
        "if (\$element->getValue() === 'error') { throw new \LogicException(); } return \$element->getValue() === 'html' ? \$element->getChildrenAsString() . \"\\n\" : parent::convert(\$element);" => 'an error or the HTML of an item',
        "return \str_replace(\"- \\n\", \"-\\t\\n\", parent::convert(\$element));" => 'a tab after the marker',
        "return \$element->getAttribute('class') === 'layout' ? \$element->getValue() : parent::convert(\$element);" => 'value of a layout table',
        "return \$element->isDescendantOf('table') && ! \$element->isDescendantOf('td') ? \$element->getValue() : parent::convert(\$element);" => 'value of a table outside of a td',
        "return \$element->getAttribute('class') === 'space' ? ' ' : parent::convert(\$element);" => 'a space for a break',
        "\$code = \$element->getValue(); return \strpos(\$code, '```') === 0 ? \$code . \"\\n\\n\" : \"~~~\\n\" . \$code . \"\\n~~~\\n\\n\";" => 'a fence of tildes',
        "return '**' . \\trim(\$element->getChildren()[0]->getValue()) . \"**\\n\\n\" . parent::convert(\$element);" => 'the first child in bold',
        "return \"````php {.b}\\n\" . \$element->getValue() . \"\\n````\";" => 'a fence with a class',
        "return \str_replace('```php', '```custom', parent::convert(\$element));" => 'another language',
        "return '| ' . \\rtrim(\$element->getValue()) . ' ';" => 'a cell',
        "return \$element->getAttribute('class') === 'inline' ? \$element->getValue() : parent::convert(\$element);" => 'value of an inline div',
    ];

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
