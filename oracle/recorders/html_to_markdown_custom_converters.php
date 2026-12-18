<?php
// league/html-to-markdown custom converter vectors
// (crates/html-to-markdown/tests/data/custom_converters.json):
//
// HtmlConverter::convert() with converters that the tests add through
// getEnvironment()->addConverter(). The converters use the extension
// points: ElementInterface accessors, PreConverterInterface and
// ConfigurationAwareInterface. crates/html-to-markdown/tests/
// custom_converter_test.rs has the same converters in Rust.
//
// Strings are base64.
// Output: crates/html-to-markdown/tests/data/custom_converters.json
// (scripts/record.sh).

use League\HTMLToMarkdown\Configuration;
use League\HTMLToMarkdown\ConfigurationAwareInterface;
use League\HTMLToMarkdown\Converter\ConverterInterface;
use League\HTMLToMarkdown\ElementInterface;
use League\HTMLToMarkdown\HtmlConverter;
use League\HTMLToMarkdown\PreConverterInterface;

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

// "inspect": a span becomes a line with what each ElementInterface accessor
// answers.
final class InspectConverter implements ConverterInterface
{
    public function convert(ElementInterface $element): string
    {
        $tag = fn (?ElementInterface $e) => null === $e ? '-' : $e->getTagName();
        $flag = fn (bool $b) => $b ? '1' : '0';
        $children = array_map(fn ($c) => $c->getTagName(), $element->getChildren());

        return '['.implode('|', [
            'tag='.$element->getTagName(),
            'value='.$element->getValue(),
            'block='.$flag($element->isBlock()),
            'text='.$flag($element->isText()),
            'ws='.$flag($element->isWhitespace()),
            'parent='.($element->hasParent() ? $tag($element->getParent()) : '-'),
            'next='.$tag($element->getNextSibling()),
            'prev='.$tag($element->getPreviousSibling()),
            'nextnode='.$tag($element->getNext()),
            'in='.$flag($element->isDescendantOf(['blockquote', 'li'])),
            'kids='.$flag($element->hasChildren()).':'.implode(',', $children),
            'pos='.$element->getSiblingPosition(),
            'level='.$element->getListItemLevel(),
            'class='.$element->getAttribute('class'),
            'html='.$element->getChildrenAsString(),
            'prevnode='.(null === ($p = $element->getPreviousSibling()) ? '-' : $p->getValue().'/'.$p->getChildrenAsString().'/'.$p->getAttribute('title').'/'.($p->hasParent() ? '1' : '0')),
        ]).']';
    }

    public function getSupportedTags(): array
    {
        return ['span'];
    }
}

// "paragraph": a pre-converter that reads the options; it numbers the
// paragraphs in the order preConvert() sees them.
final class ParagraphConverter implements ConverterInterface, PreConverterInterface, ConfigurationAwareInterface
{
    private Configuration $config;
    private int $seen = 0;

    public function setConfig(Configuration $config): void
    {
        $this->config = $config;
    }

    public function preConvert(ElementInterface $element): void
    {
        ++$this->seen;
    }

    public function convert(ElementInterface $element): string
    {
        $style = $this->config->getOption('bold_style', '?');

        return "\n\n(p".$this->seen.' '.$style.' '.trim($element->getValue()).")\n\n";
    }

    public function getSupportedTags(): array
    {
        return ['p'];
    }
}

// "failing": convert() throws.
final class FailingConverter implements ConverterInterface
{
    public function convert(ElementInterface $element): string
    {
        throw new \InvalidArgumentException('No '.$element->getTagName().' here');
    }

    public function getSupportedTags(): array
    {
        return ['em', 'i'];
    }
}

// "table": replaces the table converter that addTableConverter() puts in.
final class CellConverter implements ConverterInterface
{
    public function convert(ElementInterface $element): string
    {
        return $element->getTagName().'('.trim($element->getValue()).')';
    }

    public function getSupportedTags(): array
    {
        return ['td', 'th'];
    }
}

$cases = [
    ['inspect_paragraph', ['inspect'], [], '<p>Hello <span class="x">big <b>world</b></span> again</p>'],
    ['inspect_list', ['inspect'], [], '<ul><li>one<ul><li><span>two</span> more</li></ul></li></ul>'],
    ['inspect_blockquote', ['inspect'], [], '<blockquote><p><span>quoted</span></p></blockquote><p>after</p>'],
    ['inspect_siblings', ['inspect'], [], '<div><span>a</span><span>b</span> <span>c &amp; d</span></div>'],
    ['inspect_previous', ['inspect'], [], '<p><b title="t&quot;1">x &lt; y</b><span>s</span></p>'],
    ['inspect_empty', ['inspect'], [], '<p><span></span>tail</p>'],
    ['paragraph_default', ['paragraph'], [], '<p>one</p><div><p>two <strong>bold</strong></p></div><p>three</p>'],
    ['paragraph_option', ['paragraph'], ['bold_style' => '__'], '<p>one</p><p>two</p>'],
    ['paragraph_strip', ['paragraph'], ['strip_tags' => true], '<article><p>one</p></article>'],
    ['failing', ['failing'], [], '<p>a <em>b</em> c</p>'],
    ['failing_not_used', ['failing'], [], '<p>a <b>b</b> c</p>'],
    ['table_cells', ['table', 'cells'], [], '<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>'],
    ['table_only', ['table'], [], '<table><tr><th>A</th></tr><tr><td>1</td></tr></table>'],
    ['two_converters', ['inspect', 'paragraph'], [], '<p>x <span>y</span></p>'],
];

$records = [];
foreach ($cases as [$name, $converters, $options, $html]) {
    $record = ['name' => $name, 'converters' => $converters, 'options' => $options, 'html' => base64_encode($html)];
    try {
        $converter = new HtmlConverter($options);
        foreach ($converters as $c) {
            match ($c) {
                'inspect' => $converter->getEnvironment()->addConverter(new InspectConverter()),
                'paragraph' => $converter->getEnvironment()->addConverter(new ParagraphConverter()),
                'failing' => $converter->getEnvironment()->addConverter(new FailingConverter()),
                'table' => $converter->getEnvironment()->addConverter(new League\HTMLToMarkdown\Converter\TableConverter()),
                'cells' => $converter->getEnvironment()->addConverter(new CellConverter()),
            };
        }
        $record['output'] = base64_encode($converter->convert($html));
    } catch (\Throwable $e) {
        $record['error'] = base64_encode(sprintf('%s: %s', $e::class, $e->getMessage()));
    }
    $records[] = $record;
}

echo json_encode(['cases' => $records], \JSON_UNESCAPED_SLASHES | \JSON_PRETTY_PRINT | \JSON_THROW_ON_ERROR), "\n";
