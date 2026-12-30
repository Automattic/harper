import { EditorView } from '@codemirror/view';
import { Dialect } from 'harper.js';
import {
	addIcon,
	editorInfoField,
	MarkdownView,
	Menu,
	Notice,
	Plugin,
	sanitizeHTMLToDom,
	setIcon,
} from 'obsidian';
import logoSvg from '../logo.svg?raw';
import logoSvgDisabled from '../logo-disabled.svg?raw';
import { ConfirmModal } from './ConfirmModal';
import { HarperSettingTab, reportSaveError } from './HarperSettingTab';
import {
	addWordToDictionaryFromVisibleTooltip,
	applySuggestionFromVisibleTooltip,
	canAddWordToDictionaryFromVisibleTooltip,
	canApplySuggestionFromVisibleTooltip,
	canDismissFocusedLintTooltip,
	canIgnoreVisibleTooltipDiagnostic,
	canNavigateDiagnostics,
	dismissFocusedLintTooltip,
	ignoreVisibleTooltipDiagnostic,
	navigateDiagnostic,
} from './lint';
import { SidebarView } from './SidebarView';
import State, { type Settings } from './State';

function reportError(error: unknown) {
	console.error('Harper:', error);
	new Notice('Harper could not complete this action.');
}

export default class HarperPlugin extends Plugin {
	state: State | null = null;
	private dialectSpan: HTMLSpanElement | null = null;
	private logo: HTMLSpanElement | null = null;
	private settingsTab: HarperSettingTab | null = null;

	async onload() {
		if (typeof Response === 'undefined') {
			new Notice('Please update your Electron version before running Harper.', 0);
			return;
		}

		addIcon('harper-logo', logoSvg);
		addIcon('harper-logo-disabled', logoSvgDisabled);

		this.app.workspace.onLayoutReady(() => {
			this.state = new State(
				async (settings) => {
					await this.saveData(settings);
					this.settingsTab?.setSettings(settings);
				},
				() => this.app.workspace.updateOptions(),
				editorInfoField,
				{
					renderHtml: sanitizeHTMLToDom,
					onError: reportError,
					onDiagnostics: (results, view) =>
						this.app.workspace.trigger('harper:lint-updated', results, view),
				},
			);

			this.registerEditorExtension(this.state.getCMEditorExtensions());
			this.reloadSettingsFromDisk().catch(reportError);
		});

		this.settingsTab = new HarperSettingTab(this.app, this);
		this.addSettingTab(this.settingsTab);

		this.registerView('harper-sidebar-view', (leaf) => new SidebarView(leaf, this));
	}

	async activateSidebarView() {
		if (this.app.workspace.getLeavesOfType('harper-sidebar-view').length > 0) {
			return;
		}
		const leaf = this.app.workspace.getRightLeaf(false);
		if (leaf == null) return;
		await leaf.setViewState({
			type: 'harper-sidebar-view',
			active: true,
		});
		await this.app.workspace.revealLeaf(leaf);
		this.updateSidebar();
	}

	private updateSidebar() {
		const editorView = this.getActiveEditorView();
		if (!editorView) return;

		const leaves = this.app.workspace.getLeavesOfType('harper-sidebar-view');
		if (leaves.length > 0) {
			const sidebar = leaves[0].view as SidebarView;
			if (sidebar) {
				sidebar.update();
			}
		}
	}

	async onExternalSettingsChange() {
		await this.reloadSettingsFromDisk(false);
	}

	private async reloadSettingsFromDisk(save = true) {
		const data = (await this.loadData()) as Settings | null;
		if (this.state == null) {
			return;
		}

		await this.state.initializeFromSettings(data, false);

		if (!(data?.lintEnabled ?? true)) {
			await this.state.disableEditorLinter(false);
		} else {
			await this.state.enableEditorLinter(false);
		}

		const settings = await this.state.getSettings();
		await this.settingsTab?.reload(settings);
		if (this.logo == null) {
			this.setupStatusBar();
			this.setupCommands();
		}
		this.updateStatusBar(settings.dialect ?? Dialect.American);

		if (save) {
			await this.saveData(settings).catch(reportSaveError);
		}
	}

	private getDialectStatus(dialectNum: Dialect): string {
		const code = {
			American: 'US',
			British: 'GB',
			Australian: 'AU',
			Canadian: 'CA',
		}[Dialect[dialectNum]];
		if (code === undefined) {
			return '';
		}
		return `${code
			.split('')
			.map((c) => String.fromCodePoint(c.charCodeAt(0) + 127397))
			.join('')}${code}`;
	}

	private setupStatusBar() {
		const statusBarItem: HTMLElement = this.addStatusBarItem();
		statusBarItem.className += ' mod-clickable';

		const button = statusBarItem.createSpan({ cls: 'harper-status' });
		this.logo = button.createSpan({ cls: 'harper-status-icon' });
		this.dialectSpan = button.createSpan();

		button.addEventListener('click', (event) => {
			const menu = new Menu();

			menu.addItem((item) =>
				item
					.setTitle(`${this.state?.hasEditorLinter() ? 'Disable' : 'Enable'} automatic checking`)
					.setIcon('documents')
					.onClick(() => {
						this.toggleAutoLint().catch(reportError);
					}),
			);

			menu.addItem((item) =>
				item
					.setTitle('Ignore all errors in file')
					.setIcon('eraser')
					.onClick(() => {
						this.doIgnoreAllFlow().catch(reportError);
					}),
			);

			menu.showAtMouseEvent(event);
		});
	}

	/** Preferred over directly calling `this.state.toggleAutoLint()` */
	public async toggleAutoLint() {
		try {
			await this.state?.toggleAutoLint();
		} finally {
			this.updateStatusBar();
		}
	}

	private async toggleSidebar() {
		const existingLeaves = this.app.workspace.getLeavesOfType('harper-sidebar-view');
		if (existingLeaves.length > 0) {
			existingLeaves.forEach((leaf) => {
				leaf.detach();
			});
		} else {
			await this.activateSidebarView();
			await this.state?.reinitialize();
		}
	}

	private setupCommands() {
		this.addCommand({
			id: 'harper-toggle-auto-lint',
			name: 'Toggle automatic grammar checking',
			callback: () => {
				this.toggleAutoLint().catch(reportError);
			},
		});

		this.addCommand({
			id: 'harper-toggle-sidebar',
			name: 'Toggle spellcheck sidebar',
			callback: () => {
				this.toggleSidebar().catch(reportError);
			},
		});

		this.addCommand({
			id: 'harper-ignore-all-in-buffer',
			name: 'Ignore all errors in the open file',
			callback: () => {
				this.doIgnoreAllFlow().catch(reportError);
			},
		});

		this.addCommand({
			id: 'harper-jump-to-next-suggestion',
			name: 'Jump to next suggestion',
			checkCallback: (checking) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canNavigateDiagnostics(editorView);
				return navigateDiagnostic(editorView, 'next');
			},
		});

		this.addCommand({
			id: 'harper-jump-to-previous-suggestion',
			name: 'Jump to previous suggestion',
			checkCallback: (checking) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canNavigateDiagnostics(editorView);
				return navigateDiagnostic(editorView, 'previous');
			},
		});

		this.addCommand(this.getApplySuggestionCommand(1));
		this.addCommand(this.getApplySuggestionCommand(2));
		this.addCommand(this.getApplySuggestionCommand(3));

		this.addCommand({
			id: 'harper-add-word-to-dictionary',
			name: 'Add current word to dictionary',
			checkCallback: (checking) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canAddWordToDictionaryFromVisibleTooltip(editorView);
				return addWordToDictionaryFromVisibleTooltip(editorView);
			},
		});

		this.addCommand({
			id: 'harper-ignore-focused-diagnostic',
			name: 'Ignore focused diagnostic',
			checkCallback: (checking) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canIgnoreVisibleTooltipDiagnostic(editorView);
				return ignoreVisibleTooltipDiagnostic(editorView);
			},
		});

		this.addCommand({
			id: 'harper-dismiss-focused-tooltip',
			name: 'Dismiss focused suggestion tooltip',
			checkCallback: (checking) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canDismissFocusedLintTooltip(editorView);
				return dismissFocusedLintTooltip(editorView);
			},
		});
	}

	private getApplySuggestionCommand(n: number) {
		return {
			id: `harper-apply-suggestion-${n}`,
			name: `Apply suggestion #${n}`,
			checkCallback: (checking: boolean) => {
				const editorView = this.getActiveEditorView();
				if (!editorView) return false;
				if (checking) return canApplySuggestionFromVisibleTooltip(editorView, n);
				return applySuggestionFromVisibleTooltip(editorView, n);
			},
		};
	}

	private getActiveEditorView() {
		const editor = this.app.workspace.getActiveViewOfType(MarkdownView)?.editor;
		return editor && 'cm' in editor && editor.cm instanceof EditorView ? editor.cm : null;
	}

	/** Trigger the flow for ignoring all files in a document, including a confirmation modal. */
	public async doIgnoreAllFlow() {
		const state = this.state;
		if (state == null) return;

		const file = this.app.workspace.getActiveFile();
		if (file != null) {
			const text = await this.app.vault.read(file);

			const lints = await state.getLinter().lint(text);
			const confirmation = await ConfirmModal.ask(
				this.app,
				`Ignore ${lints.length} errors in ${file.name}?`,
				'Ignore all',
			);

			if (confirmation) {
				await state.ignoreLints(text, lints);
			}
		} else {
			new Notice('No file currently open.');
		}
	}

	public updateStatusBar(dialect?: Dialect) {
		if (this.logo != null && this.state != null) {
			setIcon(this.logo, this.state.hasEditorLinter() ? 'harper-logo' : 'harper-logo-disabled');
		}
		if (typeof dialect !== 'undefined') {
			if (this.dialectSpan != null) {
				this.dialectSpan.setText(this.getDialectStatus(dialect));
			}
		}
	}
}
