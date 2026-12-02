# harper-editor

The editor on [writewithharper.com](https://writewithharper.com): a writing surface that underlines problems as you type, a sidebar that lists them, and a status bar.
It checks text with [`harper.js`](https://www.npmjs.com/package/harper.js), so everything runs in the browser.

Install it next to `harper.js`:

```bash
npm install harper-editor harper.js
```

## On a Page That Is Not a Svelte App

`harper-editor/standalone` includes everything except `harper.js`:

```js
import { mountEditor } from 'harper-editor/standalone';
import 'harper-editor/style.css';
import { WorkerLinter } from 'harper.js';
import { slimBinary } from 'harper.js/slimBinary';

const linter = new WorkerLinter({ binary: slimBinary });
await linter.setup();

const editor = mountEditor(document.querySelector('#editor'), {
	content: 'This is an test.',
	linter,
});

// Later, to remove it:
await editor.destroy();
```

The editor fills the element it is mounted in, so give that element a height.
It uses its dark colors when it has an ancestor with the class `dark`.

## In a Svelte App

The package root exports the components themselves: `Editor`, `LazyEditor`, `LintSidebar` and `LintCard`.
They are already compiled, and compiled components can stop working under a newer version of Svelte than the one that built them.
If that happens, use `harper-editor/standalone`, which carries its own copy of Svelte.

```svelte
<script>
	import { Editor } from 'harper-editor';
	import 'harper-editor/style.css';

	let { linter } = $props();
</script>

<Editor content="This is an test." {linter} />
```
