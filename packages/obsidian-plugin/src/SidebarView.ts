import type { EditorView } from '@codemirror/view';
import { type IconName, ItemView, Menu, setIcon, type WorkspaceLeaf } from 'obsidian';
import type HarperPlugin from './index';
import type { Diagnostic } from './lint';
import { LINT_KIND_COLORS } from './lintKindColor';

export class SidebarView extends ItemView {
	constructor(leaf: WorkspaceLeaf, _plugin: HarperPlugin) {
		super(leaf);
	}

	getViewType() {
		return 'harper-sidebar-view';
	}

	getDisplayText() {
		return 'Harper Grammar';
	}

	getIcon(): IconName {
		return 'harper-logo';
	}

	async onOpen() {
		this.update();
	}

	update() {
		const container = this.containerEl;
		container.empty();

		container.addClass('harper-sidebar');
		const listContainer = container.createDiv({ cls: 'harper-error-list' });
		listContainer.id = 'harper-error-list';
		const initialCard = createCard();
		initialCard.appendChild(createTitle('Loading errors...'));
		listContainer.appendChild(initialCard);

		this.registerEvent(
			this.app.workspace.on('harper:lint-updated', (errors, editorView) => {
				listContainer.empty();

				if (!errors || errors.length === 0) {
					const card = createCard();
					const title = createTitle('No grammar errors found!');
					card.appendChild(title);
					listContainer.appendChild(card);
					return;
				}

				errors.forEach((error) => {
					createErrorCard(error, editorView, listContainer);
				});
			}),
		);
	}

	async onClose() {}
}

function createCard(): HTMLDivElement {
	return createDiv({ cls: 'harper-error-card' });
}

function createTitle(text: string, color?: string): HTMLSpanElement {
	const title = createSpan({ cls: 'harper-error-title', text });
	if (color) title.setCssProps({ '--harper-severity': color });
	return title;
}

function getSeverityColor(error: Diagnostic) {
	// find card color
	let severityColor = '';

	if (error.markClass) {
		const classes = error.markClass.split(' ');

		const harperClass = classes.find((c: string) => c.startsWith('harper-lintRange-'));
		if (harperClass) {
			const lintKind = harperClass.replace('harper-lintRange-', '');
			if (lintKind in LINT_KIND_COLORS) {
				severityColor = LINT_KIND_COLORS[lintKind as keyof typeof LINT_KIND_COLORS];
			}
		}
	}
	return severityColor;
}

function createTitleDiv(error: Diagnostic): HTMLDivElement {
	const titleDiv = createDiv({ cls: 'harper-error-row' });
	const title = createTitle(error.title || 'Harper Suggestion', getSeverityColor(error));

	// add the options ignore diagnostic and Disable Rule in a dropdown btn
	if (error.ignore || error.disable) {
		const btn = createDiv({ cls: 'harper-error-menu' });
		setIcon(btn, 'more-vertical');

		btn.onclick = (e) => {
			const menu = new Menu();

			if (error.ignore) {
				menu.addItem((item) => {
					item
						.setTitle('Ignore Diagnostic')
						.setIcon('eye-off')
						.onClick(() => {
							error.ignore?.();
						});
				});
			}
			if (error.disable) {
				menu.addItem((item) => {
					item
						.setTitle('Disable Rule')
						.setIcon('ban')
						.onClick(() => {
							error.disable?.();
						});
				});
			}

			menu.showAtMouseEvent(e);
		};

		titleDiv.appendChild(title);
		titleDiv.appendChild(btn);
	}
	return titleDiv;
}

function getWordsArroundError(error: Diagnostic, editorView: EditorView) {
	const doc = editorView.state.doc;
	const problemText = doc.sliceString(error.from, error.to);

	// get 18 char before and after the word
	const rawPrefix = doc.sliceString(Math.max(0, error.from - 18), error.from);
	const rawSuffix = doc.sliceString(error.to, Math.min(doc.length, error.to + 18));
	// trim to be only 3 words before and after.
	let prefix = rawPrefix.split(/[.!?\n]/).pop() || '';
	const prefixWords = prefix
		.trim()
		.split(/\s+/)
		.filter((w) => w.length > 0);
	prefix = prefixWords.slice(-3).join(' ');
	if (prefix.length > 0) prefix += ' ';

	let suffix = rawSuffix.split(/[.!?\n]/)[0] || '';
	const suffixWords = suffix
		.trim()
		.split(/\s+/)
		.filter((w) => w.length > 0);
	suffix = suffixWords.slice(0, 3).join(' ');
	if (suffix.length > 0) suffix = ` ${suffix}`;

	// text container
	const textContainer = createSpan({ cls: 'harper-error-context' });
	const color = getSeverityColor(error);
	if (color) textContainer.setCssProps({ '--harper-severity': color });
	textContainer.append(prefix);
	textContainer.createEl('strong', { text: problemText });
	textContainer.append(suffix);
	return textContainer;
}

function getErrorActions(error: Diagnostic, editorView: EditorView): HTMLDivElement {
	if (error.actions && error.actions.length > 0) {
		const actionConst = createDiv({ cls: 'harper-error-row' });
		error.actions.forEach((action) => {
			const btn = actionConst.createEl('button', { text: action.name, cls: 'harper-error-action' });
			btn.title = action.title;
			btn.onclick = () => {
				action.apply(editorView, error.from, error.to);
			};
		});
		return actionConst;
	}
	return createDiv();
}

function createErrorCard(error: Diagnostic, editorView: EditorView, listContainer: HTMLDivElement) {
	try {
		const card = createCard();

		const titleDiv = createTitleDiv(error);
		const textContainer = getWordsArroundError(error, editorView);
		const actionConst = getErrorActions(error, editorView);

		card.appendChild(titleDiv);
		card.appendChild(textContainer);
		card.appendChild(actionConst);

		listContainer.appendChild(card);
	} catch (err) {
		console.error('Harper Sidebar failed to read: ', err, error);
	}
}
