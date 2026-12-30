---
title: Configure Rules
description: Read and update harper.js lint configuration to enable, disable, or reset individual grammar rules.
---

# Configure Rules

We add new [rules](/docs/rules) to Harper on a daily basis.
As such, it is not recommended for consumers of `harper.js` to rely on any rule to exist.
Further, consumers should allow space (in their UI, database, etc.) for additional rules to be added whenever a new version of `harper.js` is published.

To make this easier, `harper.js` exposes a [`LintConfig`](/docs/harperjs/ref/harper.js.lintconfig.html) type, which can be obtained via `Linter.getLintConfig` and written using `Linter.setLintConfig`.

Each key refers to a specific rule. Each rule can be disabled (set the value to `false`), enabled (set the value to `true`), or reset to the default (set the value to `null`).
For example, the following code disables `SpellCheck`, enables `ExplanationMarks`, and sets `SameAs` to assume the default value.

```javascript
import { WorkerLinter } from 'harper.js';
import { binary } from 'harper.js/binary';

let linter = new WorkerLinter({ binary });

await linter.setLintConfig({
    SpellCheck: false,
    ExplanationMarks: true,
    SameAs: null,
});
```

## Structured preferences

`LintConfig` only carries switches. Some rules expose more than on or off, and describe those preferences with a `StructuredLintConfig` (also exported by `harper.js`). Its `settings` array holds tagged entries:

- `Bool`: one switch, with a `name`, its `state`, and an optional display `label`.
- `OneOfMany`: one choice among `names`, with `name` holding the selected option and optional `labels` for display.
- `Group`: a labelled and described `child` config that groups related settings.

A UI can render each entry by its tag, showing `name` as the selected option for `OneOfMany`. For example, a rule with a `OneOfMany` entry named `OxfordComma` lists `OxfordComma` and `NoOxfordComma` among its `names`.
