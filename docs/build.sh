#!/usr/bin/env bash
# Build the user guide website into docs/site/ (open docs/site/index.html).
#   ./docs/build.sh          build once
#   ./docs/build.sh serve    live preview at http://localhost:3000 (Vietnamese book;
#                            add "en" for the English one: ./docs/build.sh serve en)
# Needs mdBook: cargo install mdbook
set -euo pipefail
cd "$(dirname "$0")"

for lang in vi en; do
  cp lang-switch.js "$lang/lang-switch.js"
done

if [ "${1:-}" = "serve" ]; then
  exec mdbook serve "${2:-vi}" --open
fi

rm -rf site
for lang in vi en; do
  mdbook build "$lang"
done
cp index.html site/index.html
echo "→ $(pwd)/site/index.html"
