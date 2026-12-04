# The PHP oracle: PHP 8.4.27 on Debian bookworm's libxml2 2.9.14, the
# versions php2rust-dom-html follows. Recording and comparison only; never
# deployed.
FROM php:8.4.27-cli-bookworm

# /work is this repository (read-only); the recorder loads the package
# from /work/upstream (scripts/fetch-upstream.sh).
WORKDIR /work
ENTRYPOINT ["php", "-d", "display_errors=stderr"]
