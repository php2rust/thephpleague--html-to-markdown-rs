<?php
// What filter_var($email, FILTER_VALIDATE_EMAIL) says of email addresses,
// which LinkConverter::isValidEmail() asks: each rule of
// crates/html-to-markdown/src/email.rs from both sides, then addresses put
// together at random (a fixed seed).
//
// Output: crates/html-to-markdown/tests/data/email.json (scripts/record.sh).

$a = fn (int $n): string => str_repeat('a', $n);
// A domain of $n characters
$domain = function (int $n): string {
    $domain = 'example';
    while (strlen($domain) < $n) {
        $label = min(60, $n - strlen($domain) - 1);
        $domain = str_repeat('b', max(1, $label)).'.'.$domain;
    }

    return $domain;
};

$emails = [
    '', '@', 'a', 'a@', '@b.com', 'a@b.co', 'a@b@c.de', 'a.b+c@d-e.example', 'a..b@c.com', '.a@c.com', 'a.@c.com',
    ' a@b.co', 'a@b.co ', "a@b.co\n", 'a b@c.com', "a@b.c\u{e9}", "\u{e9}@b.co",
    // Quoted strings
    '"a"@c.com', '""@c.com', '"a".b@c.com', 'a."b"@c.com', '"a"."b"@c.com', '"a""b"@c.com', '"a"b@c.com', 'a"b"@c.com',
    '"a@c.com', 'a"@c.com', '"a b"@c.com', '"a\\ b"@c.com', '"a\\"b"@c.com', '"a\\\\"@c.com', '"a\\"@c.com',
    '"a.b"@c.com', '"a..b"@c.com', '"a@b"@c.com', '"(),:;<>[]"@c.com', "\"\u{e9}\"@c.com", "\"\\\u{e9}\"@c.com",
    // Lengths
    $a(64).'@c.com', $a(65).'@c.com', '"'.$a(64).'"@c.com', '"'.$a(65).'"@c.com', $a(61).'."b"@c.com', $a(62).'."b"@c.com',
    '"'.str_repeat('\\a', 64).'"@c.com', '"'.str_repeat('\\a', 65).'"@c.com', '"'.str_repeat('\\a', 160).'"@c.com',
    'a@'.$domain(252), 'a@'.$domain(253), 'ab@'.$domain(251), 'ab@'.$domain(252), '"a"@'.$domain(252), '"a"@'.$domain(253),
    '""@'.$domain(252), '""@'.$domain(260), '""@'.$domain(317), '""@'.$domain(318), '""@'.$domain(319),
    '"\\a"@'.$domain(252), '"\\a"@'.$domain(253), "\"\\\x7f\"@".$domain(253),
    // Domains
    'a@b', 'a@b.', 'a@.b', 'a@b..c', 'a@-b.com', 'a@b-.com', 'a@b--c.com', 'a@b.c-d', 'a@b.-c', 'a@b.c-', 'a@b_c.com',
    'a@b.c1', 'a@b.1c', 'a@1.c', 'a@1.2', 'a@127.0.0.1', 'a@xn--4ca.com', 'a@xn--4ca-.com', 'a@b.xn--p1ai',
    'a@'.str_repeat('b', 63).'.com', 'a@'.str_repeat('b', 64).'.com', 'a@b.'.str_repeat('c', 63), 'a@b.'.str_repeat('c', 64),
    'a@A.COM', 'a@"b".com',
    // Address literals
    'a@[127.0.0.1]', 'a@[127.0.0.01]', 'a@[256.0.0.1]', 'a@[127.0.0]', 'a@[127.0.0.1', 'a@127.0.0.1]', 'a@[]', 'a@[b.com]',
];
foreach ([
    '::', '::1', '1::', '1:2:3:4:5:6:7:8', '1:2:3:4:5:6:7', '1:2:3:4:5:6:7:8:9', '1:2:3:4:5::8', '1:2:3:4:5:6::8',
    '1:2:3:4:5:6::', '1:2:3:4:5:6:7::', '::3:4:5:6:7:8', '::2:3:4:5:6:7:8', '1::2::3', ':1:2:3:4:5:6:7', '1:2:3:4:5:6:7:',
    '0001::ABCD', '00001::1', 'g::1', '', ':', ':::',
    '1:2:3:4:5:6:1.2.3.4', '1:2:3:4:5:1.2.3.4', '1:2:3:4:5:6:7:1.2.3.4', '::1.2.3.4', '1:2:3:4::1.2.3.4', '1:2:3:4:5::1.2.3.4',
    '1:2:3::5:1.2.3.4', '1:2:3:4::5:1.2.3.4', '::1.2.3', '::1.2.3.256', '1.2.3.4', ':1.2.3.4', '1.2.3.4::', '1:::1.2.3.4',
] as $address) {
    $emails[] = "a@[IPv6:$address]";
}
$emails[] = 'a@[ipv6:::1]';
$emails[] = 'a@[::1]';
// Each ASCII character in an atom, in a quoted string, after a backslash and
// in a label
for ($c = 0; $c < 128; ++$c) {
    array_push($emails, 'a'.chr($c).'b@c.com', '"a'.chr($c).'b"@c.com', '"a\\'.chr($c).'b"@c.com', 'a@b'.chr($c).'c.com');
}

mt_srand(1);
$parts = ['a', 'a', 'b1', '"', '"', '\\', '.', '.', '@', '@', '-', '""', '"."', ' ', '[', ']', '1', ':', 'c.de', '@c.de', '@c.de'];
for ($i = 0; $i < 1500; ++$i) {
    $email = '';
    for ($n = mt_rand(1, 10); $n > 0; --$n) {
        $email .= $parts[mt_rand(0, count($parts) - 1)];
    }
    $emails[] = $email.(mt_rand(0, 2) ? '@c.de' : '');
}

$emails = array_values(array_unique($emails));
$valid = array_map(fn (string $email): bool => false !== filter_var($email, \FILTER_VALIDATE_EMAIL), $emails);

echo json_encode(['emails' => array_map(null, $emails, $valid)], \JSON_UNESCAPED_SLASHES | \JSON_THROW_ON_ERROR), "\n";
