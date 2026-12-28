import type { Dialect, LintConfig, LintOptions, StructuredLintConfig } from 'harper.js';
import type { UnpackedLintGroups } from 'lint-framework';
import { LRUCache } from 'lru-cache';
import type {
	ActivationKey,
	DomainStatus,
	Hotkey,
	Request,
	ResponseForRequest,
	TransportResponse,
	WeirpackMeta,
} from './protocol';

export default class ProtocolClient {
	private static readonly lintCache = new LRUCache<string, Promise<UnpackedLintGroups>>({
		max: 5000,
		ttl: 60_000,
		ttlAutopurge: true,
	});

	private static async sendRequest<TRequest extends Request>(
		request: TRequest,
	): Promise<ResponseForRequest<TRequest>> {
		const response: TransportResponse = await chrome.runtime.sendMessage(request);
		if (response.kind === 'error') {
			throw new Error(response.message);
		}
		return response as ResponseForRequest<TRequest>;
	}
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
			p = this.sendRequest({ kind: 'lint', text, domain, options }).then(
				(r) => r.lints as UnpackedLintGroups,
			);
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
		return (await this.sendRequest({ kind: 'getConfig' })).config;
	}

	public static async getStructuredLintConfig(): Promise<StructuredLintConfig> {
		return (await this.sendRequest({ kind: 'getStructuredConfig' })).config;
	}

	public static async setLintConfig(lintConfig: LintConfig): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setConfig', config: lintConfig });
	}

	public static async setRuleEnabled(ruleId: string, enabled: boolean): Promise<void> {
		const config = await this.getLintConfig();
		const nextConfig: LintConfig = { ...config, [ruleId]: enabled };
		await this.setLintConfig(nextConfig);
	}

	public static async getLintDescriptions(): Promise<Record<string, string>> {
		return (await this.sendRequest({ kind: 'getLintDescriptions' })).descriptions;
	}

	public static async getDialect(): Promise<Dialect> {
		return (await this.sendRequest({ kind: 'getDialect' })).dialect;
	}

	public static async setDialect(dialect: Dialect): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setDialect', dialect });
	}

	public static async getIsolateEnglish(): Promise<boolean> {
		return (await this.sendRequest({ kind: 'getIsolateEnglish' })).isolateEnglish;
	}

	public static async setIsolateEnglish(isolateEnglish: boolean): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setIsolateEnglish', isolateEnglish });
	}

	/** Read whether pointer hover should open suggestion popups. */
	public static async getOpenSuggestionsOnHover(): Promise<boolean> {
		return (await this.sendRequest({ kind: 'getOpenSuggestionsOnHover' })).enabled;
	}

	/** Persist the optional hover behavior for all extension tabs. */
	public static async setOpenSuggestionsOnHover(enabled: boolean): Promise<void> {
		await this.sendRequest({ kind: 'setOpenSuggestionsOnHover', enabled });
	}

	public static async getDelay(): Promise<number> {
		return (await this.sendRequest({ kind: 'getDelay' })).delay;
	}

	public static async setDelay(delay: number): Promise<void> {
		await this.sendRequest({ kind: 'setDelay', delay });
	}

	public static async getDomainEnabled(domain: string): Promise<boolean> {
		return (await this.sendRequest({ kind: 'getDomainStatus', domain })).enabled;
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
		const response = await this.sendRequest({
			kind: 'setDomainStatus',
			enabled,
			domain,
			overrideValue,
		});

		if (response.changed) {
			this.lintCache.clear();
		}
	}

	public static async getConfiguredDomains(): Promise<DomainStatus[]> {
		return (await this.sendRequest({ kind: 'getConfiguredDomains' })).domains;
	}

	public static async setDefaultDomainsEnabled(enabled: boolean): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setDefaultDomainsStatus', enabled });
	}

	public static async resetDomain(domain: string): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'resetDomain', domain });
	}

	public static async getDefaultEnabled(): Promise<boolean> {
		return (await this.sendRequest({ kind: 'getDefaultStatus' })).enabled;
	}

	public static async getEnabledDomains(): Promise<string[]> {
		return (await this.sendRequest({ kind: 'getEnabledDomains' })).domains;
	}

	public static async setDefaultEnabled(enabled: boolean): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setDefaultStatus', enabled });
	}

	public static async getActivationKey(): Promise<ActivationKey> {
		return (await this.sendRequest({ kind: 'getActivationKey' })).key;
	}

	public static async getHotkey(): Promise<Hotkey> {
		return (await this.sendRequest({ kind: 'getHotkey' })).hotkey;
	}

	public static async setHotkey(hotkey: Hotkey): Promise<void> {
		const modifiers = hotkey.modifiers;
		const hotkeyCopy = {
			modifiers: [...modifiers], // Create a new array
			key: hotkey.key,
		};
		await this.sendRequest({ kind: 'setHotkey', hotkey: hotkeyCopy });
	}

	public static async setActivationKey(key: ActivationKey): Promise<void> {
		await this.sendRequest({ kind: 'setActivationKey', key });
	}

	public static async addToUserDictionary(words: string[]): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'addToUserDictionary', words });
	}

	public static async setUserDictionary(words: string[]): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'setUserDictionary', words });
	}

	public static async getUserDictionary(): Promise<string[]> {
		return (await this.sendRequest({ kind: 'getUserDictionary' })).words;
	}

	public static async getInstalledOn(): Promise<string | null> {
		return (await this.sendRequest({ kind: 'getInstalledOn' })).installedOn;
	}

	public static async getReviewed(): Promise<boolean> {
		return (await this.sendRequest({ kind: 'getReviewed' })).reviewed;
	}

	public static async setReviewed(reviewed: boolean): Promise<void> {
		await this.sendRequest({ kind: 'setReviewed', reviewed });
	}

	/** Clear and persist ignored suggestions for all websites. Open pages may need a reload. */
	public static async clearIgnoredLints(): Promise<void> {
		const response = await this.sendRequest({ kind: 'clearIgnoredLints' });
		if (!response.success) {
			throw new Error('Could not clear ignored suggestions. Please try again.');
		}
	}

	public static async ignoreHash(hash: string): Promise<void> {
		await this.sendRequest({ kind: 'ignoreLint', contextHash: hash });
		this.lintCache.clear();
	}

	public static async openReportError(
		example: string,
		ruleId: string,
		feedback: string,
	): Promise<void> {
		await this.sendRequest({
			kind: 'openReportError',
			example,
			rule_id: ruleId,
			feedback,
		});
	}

	public static async openOptions(): Promise<void> {
		// Use background to open options to support content scripts reliably
		await this.sendRequest({ kind: 'openOptions' });
	}

	public static async postFormData(
		url: string,
		formData: Record<string, string>,
	): Promise<boolean> {
		return (await this.sendRequest({ kind: 'postFormData', url, formData })).success;
	}

	public static async getWeirpacks(): Promise<WeirpackMeta[]> {
		return (await this.sendRequest({ kind: 'getWeirpacks' })).weirpacks;
	}

	public static async addWeirpack(filename: string, bytes: Uint8Array): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({
			kind: 'addWeirpack',
			filename,
			bytes: Array.from(bytes),
		});
	}

	public static async removeWeirpack(id: string): Promise<void> {
		this.lintCache.clear();
		await this.sendRequest({ kind: 'removeWeirpack', id });
	}
}
