import {
	type Dialect,
	type LintConfig,
	type LintOptions,
	type StructuredLintConfig,
	SuggestionKind,
} from 'harper.js';
import type { SuggestionAction, UnpackedLintGroups } from 'lint-framework';
import { LRUCache } from 'lru-cache';
import { deleteUpload, withUploadStore } from './indexedDBUtilities';
import type {
	ActivationKey,
	AddWeirpackRequest,
	AddWeirpackResponse,
	DomainStatus,
	Hotkey,
	SetDomainStatusResponse,
	SubmitSuggestionActionRequest,
	SubmitSuggestionFeedbackRequest,
	SubmitSuggestionFeedbackResponse,
	WeirpackMeta,
} from './protocol';

export default class ProtocolClient {
	private static readonly lintCache = new LRUCache<string, Promise<UnpackedLintGroups>>({
		max: 5000,
		ttl: 60_000,
		ttlAutopurge: true,
	});

	private static cacheKey(text: string, domain: string, options?: LintOptions): string {
		return JSON.stringify([
			domain,
			text,
			options?.language ?? 'markdown',
			options?.forceAllHeadings ?? false,
			options?.regex_mask ?? null,
			options?.dedup ?? true,
			options?.isolateEnglish ?? false,
		]);
	}

	public static async lint(
		text: string,
		domain: string,
		options?: LintOptions,
	): Promise<UnpackedLintGroups> {
		const key = this.cacheKey(text, domain, options);
		let p = this.lintCache.get(key);
		if (!p) {
			p = chrome.runtime.sendMessage({ kind: 'lint', text, domain, options }).then((r) => {
				const lints = r.lints as UnpackedLintGroups;
				// Retry pending results on a later poll, but leave time for the idle task.
				// Do not restore an entry cleared by a configuration change while awaiting RPC.
				if (
					p &&
					this.lintCache.peek(key) === p &&
					Object.values(lints).some((group) =>
						group.some((lint) =>
							lint.suggestions.some((suggestion) => suggestion.kind === SuggestionKind.Pending),
						),
					)
				) {
					this.lintCache.set(key, p, { ttl: 2000 });
				}
				return lints;
			});
			this.lintCache.set(key, p);
		}
		return p;
	}

	/**
	 * Wake the background so the browser does not suspend it while a page is open.
	 * Deliberately bypasses `lintCache`: a cached ping would reach the background
	 * only once per cache TTL, which is longer than the browser's idle timeout.
	 */
	public static async keepAlive(): Promise<void> {
		await chrome.runtime.sendMessage({
			kind: 'lint',
			text: '',
			domain: 'example.com',
			options: {},
		});
	}

	public static async getLintConfig(): Promise<LintConfig> {
		return (await chrome.runtime.sendMessage({ kind: 'getConfig' })).config;
	}

	public static async getStructuredLintConfig(): Promise<StructuredLintConfig> {
		return (await chrome.runtime.sendMessage({ kind: 'getStructuredConfig' })).config;
	}

	public static async setLintConfig(lintConfig: LintConfig): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setConfig', config: lintConfig });
	}

	public static async setRuleEnabled(ruleId: string, enabled: boolean): Promise<void> {
		const config = await this.getLintConfig();
		const nextConfig: LintConfig = { ...config, [ruleId]: enabled };
		await this.setLintConfig(nextConfig);
	}

	public static async getLintDescriptions(): Promise<Record<string, string>> {
		return (await chrome.runtime.sendMessage({ kind: 'getLintDescriptions' })).descriptions;
	}

	public static async getDialect(): Promise<Dialect> {
		return (await chrome.runtime.sendMessage({ kind: 'getDialect' })).dialect;
	}

	public static async setDialect(dialect: Dialect): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setDialect', dialect });
	}

	public static async getIsolateEnglish(): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'getIsolateEnglish' })).isolateEnglish;
	}

	public static async setIsolateEnglish(isolateEnglish: boolean): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setIsolateEnglish', isolateEnglish });
	}

	/** Read whether pointer hover should open suggestion popups. */
	public static async getOpenSuggestionsOnHover(): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'getOpenSuggestionsOnHover' })).enabled;
	}

	/** Persist the optional hover behavior for all extension tabs. */
	public static async setOpenSuggestionsOnHover(enabled: boolean): Promise<void> {
		await chrome.runtime.sendMessage({ kind: 'setOpenSuggestionsOnHover', enabled });
	}

	public static async getDelay(): Promise<number> {
		return (await chrome.runtime.sendMessage({ kind: 'getDelay' })).delay;
	}

	public static async setDelay(delay: number): Promise<void> {
		await chrome.runtime.sendMessage({ kind: 'setDelay', delay });
	}

	public static async getDomainEnabled(domain: string): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'getDomainStatus', domain })).enabled;
	}

	/** Set whether Harper is enabled for a given domain.
	 *
	 * @param overrideValue dictates whether this should override a previous setting.
	 * */
	public static async setDomainEnabled(
		domain: string,
		enabled: boolean,
		overrideValue = true,
	): Promise<void> {
		const response = (await chrome.runtime.sendMessage({
			kind: 'setDomainStatus',
			enabled,
			domain,
			overrideValue,
		})) as SetDomainStatusResponse;

		if (response.changed) {
			this.lintCache.clear();
		}
	}

	public static async getConfiguredDomains(): Promise<DomainStatus[]> {
		return (await chrome.runtime.sendMessage({ kind: 'getConfiguredDomains' })).domains;
	}

	public static async setDefaultDomainsEnabled(enabled: boolean): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setDefaultDomainsStatus', enabled });
	}

	public static async resetDomain(domain: string): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'resetDomain', domain });
	}

	public static async getDefaultEnabled(): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'getDefaultStatus' })).enabled;
	}

	public static async getEnabledDomains(): Promise<string[]> {
		return (await chrome.runtime.sendMessage({ kind: 'getEnabledDomains' })).domains;
	}

	public static async setDefaultEnabled(enabled: boolean): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setDefaultStatus', enabled });
	}

	public static async getActivationKey(): Promise<ActivationKey> {
		return (await chrome.runtime.sendMessage({ kind: 'getActivationKey' })).key;
	}

	public static async getHotkey(): Promise<Hotkey> {
		return (await chrome.runtime.sendMessage({ kind: 'getHotkey' })).hotkey;
	}

	public static async setHotkey(hotkey: Hotkey): Promise<void> {
		const modifiers = hotkey.modifiers;
		const hotkeyCopy = {
			modifiers: [...modifiers], // Create a new array
			key: hotkey.key,
		};
		await chrome.runtime.sendMessage({ kind: 'setHotkey', hotkey: hotkeyCopy });
	}

	public static async setActivationKey(key: ActivationKey): Promise<void> {
		await chrome.runtime.sendMessage({ kind: 'setActivationKey', key });
	}

	public static async addToUserDictionary(words: string[]): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'addToUserDictionary', words });
	}

	public static async setUserDictionary(words: string[]): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'setUserDictionary', words });
	}

	public static async getUserDictionary(): Promise<string[]> {
		return (await chrome.runtime.sendMessage({ kind: 'getUserDictionary' })).words;
	}

	public static async getInstalledOn(): Promise<string | null> {
		return (await chrome.runtime.sendMessage({ kind: 'getInstalledOn' })).installedOn;
	}

	public static async getReviewed(): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'getReviewed' })).reviewed;
	}

	public static async setReviewed(reviewed: boolean): Promise<void> {
		await chrome.runtime.sendMessage({ kind: 'setReviewed', reviewed });
	}

	/** Clear and persist ignored suggestions for all websites. Open pages may need a reload. */
	public static async clearIgnoredLints(): Promise<void> {
		const response = await chrome.runtime.sendMessage({ kind: 'clearIgnoredLints' });
		if (response?.kind !== 'clearIgnoredLints' || !response.success) {
			throw new Error('Could not clear ignored suggestions. Please try again.');
		}
	}

	public static async ignoreHash(hash: string): Promise<void> {
		await chrome.runtime.sendMessage({ kind: 'ignoreLint', contextHash: hash });
		this.lintCache.clear();
	}

	public static async openReportError(
		example: string,
		ruleId: string,
		feedback: string,
	): Promise<void> {
		await chrome.runtime.sendMessage({
			kind: 'openReportError',
			example,
			rule_id: ruleId,
			feedback,
		});
	}

	public static async openOptions(): Promise<void> {
		// Use background to open options to support content scripts reliably
		await chrome.runtime.sendMessage({ kind: 'openOptions' });
	}

	public static async postFormData(
		url: string,
		formData: Record<string, string>,
	): Promise<boolean> {
		return (await chrome.runtime.sendMessage({ kind: 'postFormData', url, formData })).success;
	}

	public static async submitSuggestionAction(
		ruleId: string,
		action: SuggestionAction,
		context?: string,
	): Promise<void> {
		const request: SubmitSuggestionActionRequest = {
			kind: 'submitSuggestionAction',
			ruleId,
			action,
			context,
		};
		await chrome.runtime.sendMessage(request);
	}

	public static async submitSuggestionFeedback(
		ruleId: string,
		rating: number,
		comment: string,
		context?: string,
	): Promise<boolean> {
		const request: SubmitSuggestionFeedbackRequest = {
			kind: 'submitSuggestionFeedback',
			ruleId,
			rating,
			comment,
			context,
		};
		const response: SubmitSuggestionFeedbackResponse = await chrome.runtime.sendMessage(request);
		return response?.success === true;
	}

	public static async getWeirpacks(): Promise<WeirpackMeta[]> {
		return (await chrome.runtime.sendMessage({ kind: 'getWeirpacks' })).weirpacks;
	}

	/** Commit the file before sending its ID. Time-ordered keys allow cleanup without reading old files. */
	private static async stageWeirpack(file: File): Promise<string> {
		const id = `${new Date().toISOString()}:${crypto.randomUUID()}`;
		const yesterday = new Date(Date.now() - 24 * 60 * 60 * 1000).toISOString();
		await withUploadStore('readwrite', (store) => {
			store.delete(IDBKeyRange.upperBound(yesterday));
			return store.add(file, id);
		});
		return id;
	}

	/** Send files up to 1 MiB inline. For larger files, send only the committed staging ID. */
	public static async addWeirpack(file: File): Promise<void> {
		this.lintCache.clear();

		const payload =
			file.size > 1024 * 1024
				? { uploadId: await this.stageWeirpack(file) }
				: { bytes: Array.from(new Uint8Array(await file.arrayBuffer())) };
		const request: AddWeirpackRequest = { kind: 'addWeirpack', filename: file.name, ...payload };

		let response: AddWeirpackResponse | undefined;
		try {
			response = await chrome.runtime.sendMessage(request);
			if (!response) throw new Error('No Weirpack upload response.');
		} catch (error) {
			if (payload.uploadId) await deleteUpload(payload.uploadId);
			throw error;
		}

		if (!response.success) throw new Error(response.error);
	}

	public static async removeWeirpack(id: string): Promise<void> {
		this.lintCache.clear();
		await chrome.runtime.sendMessage({ kind: 'removeWeirpack', id });
	}
}
