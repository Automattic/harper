#!/usr/bin/env bash

set -eo pipefail

# Writes the API reference as Markdown, in ./markdown. The Docs workflow sends it to the website.
pnpm api-extractor run
pnpm api-documenter markdown -i temp
