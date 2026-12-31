import '@webcomponents/custom-elements';
import {
	getClosestBlockAncestor,
	isVisible,
	LintFramework,
	leafNodes,
	type UnpackedLint,
} from 'lint-framework';
import isSubstack from '../isSubstack';
import isWordPress from '../isWordPress';
import ProtocolClient from '../ProtocolClient';
import { createGoogleDocsBridgeSync, isGoogleDocsPage } from './googleDocs';

if (isWordPress() || isSubstack()) {
	ProtocolClient.setDomainEnabled(window.location.hostname, true, false);
}

const fw = new LintFramework(
	(text, domain, options) => ProtocolClient.lint(text, domain, options),
	{
		ignoreLint: (hash) => ProtocolClient.ignoreHash(hash),
		getActivationKey: () => ProtocolClient.getActivationKey(),
		getHotkey: () => ProtocolClient.getHotkey(),
		getDelay: () => ProtocolClient.getDelay(),
		openOptions: () => ProtocolClient.openOptions(),
		addToUserDictionary: (words) => ProtocolClient.addToUserDictionary(words),
		reportError: (lint: UnpackedLint, ruleId: string) =>
			ProtocolClient.openReportError(lintContext(lint), ruleId, ''),
		feedback:
			__SUGGESTION_FEEDBACK__ && __SUGGESTION_FEEDBACK__.starRatingOdds > 0
				? {
						starRatingOdds: __SUGGESTION_FEEDBACK__.starRatingOdds,
						contextForLint: __SUGGESTION_FEEDBACK__.includeContext ? lintContext : undefined,
						submit: ProtocolClient.submitSuggestionFeedback,
					}
				: undefined,
		submitSuggestionAction: __SUGGESTION_FEEDBACK__?.suggestionActionsEnabled
			? (ruleId, action, lint) =>
					ProtocolClient.submitSuggestionAction(
						ruleId,
						action,
						__SUGGESTION_FEEDBACK__?.includeContext ? lintContext(lint) : undefined,
					)
			: undefined,
		setRuleEnabled: async (ruleId, enabled) => {
			await ProtocolClient.setRuleEnabled(ruleId, enabled);
			fw.update();
		},
	},
);

// Read once at startup; changes to this preference require a page reload.
ProtocolClient.getOpenSuggestionsOnHover()
	.then((enabled) => fw.setOpenSuggestionsOnHover(enabled))
	.catch((error) => console.error('Failed to load suggestion hover setting:', error));

const syncGoogleDocsBridge = createGoogleDocsBridgeSync(fw);

/** Use the flagged text and up to 15 characters on each side, as in manual lint reports. */
function lintContext({ source, span: { start, end } }: UnpackedLint): string {
	const normalizedStart = Math.max(0, Math.min(start, source.length));
	const normalizedEnd = Math.max(normalizedStart, Math.min(end, source.length));
	const contextStart = Math.max(0, normalizedStart - 15);
	const contextEnd = Math.min(source.length, normalizedEnd + 15);

	return source.slice(contextStart, contextEnd);
}

// Firefox suspends an idle event page after 30 seconds. One ping every 20 seconds from the top
// frame of each tab keeps it alive; pinging from every frame on every tick costs real CPU on pages
// with many iframes.
const KEEP_ALIVE_INTERVAL_MS = 20_000;
let lastKeepAlive = 0;

const keepAliveCallback = () => {
	if (window === window.top && Date.now() - lastKeepAlive >= KEEP_ALIVE_INTERVAL_MS) {
		lastKeepAlive = Date.now();
		ProtocolClient.keepAlive().catch(() => {});
	}
	void syncGoogleDocsBridge();

	setTimeout(keepAliveCallback, 400);
};

keepAliveCallback();

/**
 * Returns the reasons Harper should skip this textarea while scanning for targets.
 * An empty array means the textarea is eligible to be added.
 */
function getTextareaReasons(element: HTMLTextAreaElement, requireVisible: boolean): string[] {
	const reasons = [];

	if (requireVisible && !isVisible(element)) {
		reasons.push('not-visible');
	}

	if (element.getAttribute('data-enable-grammarly') === 'false') {
		reasons.push('grammarly-disabled');
	}

	if (element.disabled) {
		reasons.push('disabled');
	}

	if (element.readOnly) {
		reasons.push('readonly');
	}

	return reasons;
}

function maybeAddTextareaTarget(element: HTMLTextAreaElement, requireVisible: boolean) {
	const reasons = getTextareaReasons(element, requireVisible);
	if (reasons.length > 0) {
		return;
	}

	fw.addTarget(element);
}

function scan() {
	void syncGoogleDocsBridge();

	if (isGoogleDocsPage()) {
		return;
	}

	document.querySelectorAll<HTMLTextAreaElement>('textarea').forEach((element) => {
		maybeAddTextareaTarget(element, true);
	});

	document
		.querySelectorAll<HTMLInputElement>('input[type="text"][spellcheck="true"]')
		.forEach((element) => {
			if (element.disabled || element.readOnly) {
				return;
			}

			fw.addTarget(element);
		});

	document
		.querySelectorAll('[data-testid="gutenberg-editor"], .block-editor-iframe__body')
		.forEach((element) => {
			const leafs = leafNodes(element);

			const seenBlockContainers = new Set<Element>();

			for (const leaf of leafs) {
				const blockContainer = getClosestBlockAncestor(leaf, element);

				if (!blockContainer || seenBlockContainers.has(blockContainer)) {
					continue;
				}

				seenBlockContainers.add(blockContainer);

				if (!isVisible(blockContainer)) {
					continue;
				}

				fw.addTarget(blockContainer);
			}
		});

	document
		.querySelectorAll<HTMLElement>('.cm-editor .cm-content[contenteditable="true"]')
		.forEach((element) => {
			const isTypstPlayground = window.location.hostname === 'typst.app';
			const explicitlyTypst = element.getAttribute('data-language') === 'typst';

			if (!isTypstPlayground && !explicitlyTypst) {
				return;
			}

			if (element.closest('[contenteditable="false"],[disabled],[readonly]') != null) {
				return;
			}

			if (!isVisible(element)) {
				return;
			}

			element.setAttribute('data-language', 'typst');
			fw.addTarget(element);
		});

	document.querySelectorAll('[contenteditable="true"],[contenteditable]').forEach((element) => {
		if (element.classList.contains('cm-content') && element.closest('.cm-editor') != null) {
			return;
		}

		const isLexicalEditor = element.getAttribute('data-lexical-editor') === 'true';
		// Slack's message compose box (Quill-based) sets spellcheck="false" and provides its own
		// spelling/autocomplete UI, but otherwise behaves like a normal rich-text contenteditable
		// editor, so treat it the same way we treat Lexical editors: don't skip it purely because
		// spellcheck is disabled.
		const isQuillEditor = element.classList.contains('ql-editor');
		// Hermes disables browser spellcheck because its composer also accepts commands and code.
		const isHermesComposer = element.matches(
			'[data-slot="composer-surface"] [data-slot="composer-rich-input"][role="textbox"][contenteditable="true"]',
		);
		// Allow Gmail and Outlook compose fields even when they disable browser spellcheck.
		const isWebmail =
			window.location.hostname === 'mail.google.com' ||
			window.location.hostname === 'outlook.live.com';

		if (
			element.matches('[role="combobox"]') ||
			element.getAttribute('data-enable-grammarly') === 'false' ||
			(element.getAttribute('spellcheck') === 'false' &&
				!isWebmail &&
				!isLexicalEditor &&
				!isQuillEditor &&
				!isHermesComposer &&
				element.getAttribute('data-language') !== 'markdown')
		) {
			return;
		}

		if (element.classList.contains('ck-editor__editable')) {
			element.querySelectorAll('p').forEach((paragraph) => {
				if (paragraph.closest('[contenteditable="false"],[disabled],[readonly]') != null) {
					return;
				}

				if (!isVisible(paragraph)) {
					return;
				}

				fw.addTarget(paragraph);
			});

			return;
		}

		const leafs = leafNodes(element);

		const seenBlockContainers = new Set<Element>();

		for (const leaf of leafs) {
			// Use `isContentEditable` rather than `closest('[contenteditable="false"]')`: editors
			// such as the non-iframed block editor put editable blocks inside a non-editable wrapper.
			const leafElement = leaf instanceof Element ? leaf : leaf.parentElement;
			if (
				!(leafElement instanceof HTMLElement) ||
				!leafElement.isContentEditable ||
				leafElement.closest('[disabled],[readonly]') != null
			) {
				continue;
			}

			const blockContainer = getClosestBlockAncestor(leaf, element);

			if (!blockContainer || seenBlockContainers.has(blockContainer)) {
				continue;
			}

			seenBlockContainers.add(blockContainer);

			if (!isVisible(blockContainer)) {
				continue;
			}

			fw.addTarget(blockContainer);
		}

		// An empty editor can be its own target before the host inserts paragraphs.
		// Stop linting that ancestor once all its leaves belong to closer blocks.
		if (
			!element.matches('textarea, input') &&
			!seenBlockContainers.has(element) &&
			fw.hasTarget(element)
		) {
			void fw.removeTarget(element as HTMLElement);
		}
	});
}

scan();
new MutationObserver(scan).observe(document.body, {
	childList: true,
	subtree: true,
});

document.addEventListener(
	'focusin',
	(event) => {
		const target = event.target;
		if (!(target instanceof HTMLTextAreaElement)) {
			return;
		}

		maybeAddTextareaTarget(target, false);
	},
	{ capture: true },
);

setTimeout(scan, 1000);
