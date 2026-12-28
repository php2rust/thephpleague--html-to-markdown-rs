#!/usr/bin/env bash
# Record test vectors from real PHP and league/html-to-markdown (the oracle in
# oracle/, Docker) into the crate's tests/data/.
#
#   scripts/record.sh    crates/html-to-markdown/tests/data/html_to_markdown.json
#                        (HtmlConverter::convert() for every
#                        call of HtmlConverterTest)
#                        crates/html-to-markdown/tests/data/custom_converters.json
#                        (convert() with converters added to the environment)
#                        crates/html-to-markdown/tests/data/depth.json
#                        (convert() of documents with 100 to 100,000 open
#                        elements)
#                        crates/html-to-markdown/tests/data/pathological.json
#                        (hashes of convert() for the cases of
#                        tests/pathological/test.php)
#                        crates/html-to-markdown/tests/data/environment.json
#                        (convert() with other environments and options)
#                        crates/html-to-markdown/tests/data/email.json
#                        (what FILTER_VALIDATE_EMAIL says of addresses)
#
# Run scripts/fetch-upstream.sh first: the recorder loads the package from
# upstream/.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
export MSYS_NO_PATHCONV=1

if [[ ! -d upstream/league/html-to-markdown ]]; then
    echo "upstream/ is not fetched: run scripts/fetch-upstream.sh" >&2
    exit 1
fi

# Build the image first, with its log on stderr, so that the build log
# does not go into the recorder's JSON output.
docker compose -f oracle/compose.yaml build php >&2
out=crates/html-to-markdown/tests/data/html_to_markdown.json
mkdir -p oracle/out
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["converter"]), "converter calls")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"

out=crates/html-to-markdown/tests/data/custom_converters.json
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown_custom_converters.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["cases"]), "custom converter cases")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"

out=crates/html-to-markdown/tests/data/depth.json
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown_depth.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["cases"]), "deeply nested documents")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"

out=crates/html-to-markdown/tests/data/pathological.json
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown_pathological.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["cases"]), "pathological cases")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"

out=crates/html-to-markdown/tests/data/environment.json
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown_environment.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["cases"]), "environments")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"

out=crates/html-to-markdown/tests/data/email.json
tmp=$(mktemp -p oracle/out)
docker compose -f oracle/compose.yaml run --rm -T php oracle/recorders/html_to_markdown_email.php > "$tmp"
python -c 'import json,sys; d=json.load(open(sys.argv[1], encoding="utf-8")); print(len(d["emails"]), "email addresses")' "$tmp"
mv "$tmp" "$out"
echo "written to $out"
