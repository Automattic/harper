---
title: Website
description: Find the parts of writewithharper.com that come from the Harper repository (the documentation, the editor and Weir Studio) and learn how to change each.
---

# Website

[writewithharper.com](https://writewithharper.com) is a WordPress site. Its theme and plugins are not in this repository.
What the site takes from this repository is the documentation, the editor and Weir Studio.
It takes each of them from a published release, so a change merged into `master` appears on the site with the next release.

Make sure you read the [introduction to contributing](./introduction.md) and [committing](./committing.md) guides before opening a pull request.

## Environment

Make sure you have [Set up your environment](./environment.md). 

## Where Code Lives

| Path | Purpose |
| --- | --- |
| `docs/` | Contributor and user documentation (this page is `docs/contributors/website.md`) |
| `.github/scripts/publish-docs.mjs` | Sends the documentation to the website when a release is published |
| `packages/harper.js/docs.sh` | Generates the `harper.js` API reference, which is sent with the documentation |
| `packages/harper-editor/` | The Harper editor shown on the homepage, in the docs and at `/editor` |
| `.github/workflows/website_editor.yml` | Attaches a build of the editor to each release, which the website downloads once the release is published |
| `packages/weir-studio/` | Weir Studio, shown at `/weir/studio` |
| `.github/workflows/website_weir_studio.yml` | Attaches a build of Weir Studio to each release, which the website downloads in the same way |
| `packages/lint-framework/` | Browser linting UI (underlines, popups) reused by the editor and extensions |
| `packages/components/` | Shared UI primitives consumed by the editor, Weir Studio and other packages |
| `packages/harper.js/` | JavaScript API over `harper-wasm` |

## Updating the Documentation

The Harper documentation (available on this site) is in the `docs` folder at the root of the repository.
Each page is one Markdown file: `docs/integrations/obsidian.md` is published at `/docs/integrations/obsidian`.

The website shows the docs as they are in the latest release, so that they describe the version people have installed.
When a release is published, the **Docs** workflow sends the files that changed since the last one to the website, which turns them into pages.
A change to `docs` on `master` therefore appears on the website with the next release.
Adding a file adds a page, and deleting a file removes its page.

The docs are plain Markdown, as on GitHub, with no HTML and no Svelte.

- Start each page with frontmatter that has a `title` and a one-sentence `description`.
- Register a new page in `docs/sidebar.json` so it appears in the left navigation pane. A new folder of pages needs a group with a `section` in that file.
- Link to another page with a relative link to its file, such as `[the language server](../integrations/language-server.md#Configuration)`. Each heading's anchor is its text with punctuation dropped and spaces turned into hyphens: "Code Actions" is `#Code-Actions`.
- Put images in `docs/images` and show them with a relative path, such as `![The popup](../images/popup.png)`. The website loads them from this repository on GitHub.

Three things Markdown cannot say are written as code fences with a special label.

- To show a file from the repository, write an empty code fence labelled with the language and `file=`, followed by the file's path from the repository root. For example, a fence labelled `ts file=packages/harper.js/src/Linter.ts` shows that file.
- A fence labelled `harper-editor` becomes a live editor that starts with the text inside the fence.
- A fence labelled `harper-rules` becomes the table of every rule.

## Working on the Editor

The editor is the `harper-editor` package, which Harper Desktop uses too.
`just build-editor-embed` makes the build the website shows, in `packages/harper-editor/build/embed`: plain files a page loads with one `import()`, the grammar engine among them.

## Working on Weir Studio

The recommended way to start a dev server:

```bash
just dev-weir-studio
```

This builds the studio's dependencies and serves it on a page of its own.
You do not need to rerun anything to hot-reload changes to the `weir-studio` package.
If you make changes to a dependency package (i.e. `components`, `harper.js`), you MUST rerun `just dev-weir-studio` to see the changes appear.

`just build-weir-studio-embed` makes the build the website shows, in `packages/weir-studio/build`.

## Related Reading

- [Harper's architecture](./architecture.md) — how `harper-core`, `harper.js`, and integrations fit together
- [Reviewing pull requests](./review.md) — ways to fetch artifacts and test patches
- [`harper.js` documentation](../harperjs/introduction.md) — the API the editor and Weir Studio lint with
