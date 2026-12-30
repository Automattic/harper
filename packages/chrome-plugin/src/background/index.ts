import {
	createBinaryModuleFromUrl,
	type Dialect,
	type LintConfig,
	LocalLinter,
	unpackWeirpackBytes,
} from 'harper.js';
import { SuggestionAction, type UnpackedLintGroups, unpackLint } from 'lint-framework';
import { deleteUpload, withUploadStore, withWeirpackStore } from '../indexedDBUtilities';
import type { PopupState } from '../PopupState';
import {
	ActivationKey,
	type AddToUserDictionaryRequest,
	type AddWeirpackRequest,
	type AddWeirpackResponse,
	type ClearIgnoredLintsResponse,
	createUnitResponse,
	type GetActivationKeyResponse,
	type GetConfigRequest,
	type GetConfigResponse,
	type GetConfiguredDomainsResponse,
	type GetDefaultStatusResponse,
	type GetDelayRequest,
	type GetDelayResponse,
	type GetDialectRequest,
	type GetDialectResponse,
	type GetDomainStatusRequest,
	type GetDomainStatusResponse,
	type GetEnabledDomainsResponse,
	type GetHotkeyResponse,
	type GetInstalledOnRequest,
	type GetInstalledOnResponse,
	type GetIsolateEnglishResponse,
	type GetLintDescriptionsRequest,
	type GetLintDescriptionsResponse,
	type GetReviewedRequest,
	type GetReviewedResponse,
	type GetStructuredConfigResponse,
	type GetUserDictionaryResponse,
	type GetWeirpacksResponse,
	type Hotkey,
	type IgnoreLintRequest,
	type LintRequest,
	type LintResponse,
	type OpenReportErrorRequest,
	type PostFormDataRequest,
	type PostFormDataResponse,
	type RemoveWeirpackRequest,
	type Request,
	type ResetDomainRequest,
	type Response,
	type SetActivationKeyRequest,
	type SetConfigRequest,
	type SetDefaultDomainsStatusRequest,
	type SetDefaultStatusRequest,
	type SetDelayRequest,
	type SetDialectRequest,
	type SetDomainStatusRequest,
	type SetDomainStatusResponse,
	type SetHotkeyRequest,
	type SetIsolateEnglishRequest,
	type SetReviewedRequest,
	type SetUserDictionaryRequest,
	type SubmitSuggestionActionRequest,
	type SubmitSuggestionActionResponse,
	type SubmitSuggestionFeedbackRequest,
	type SubmitSuggestionFeedbackResponse,
	type UnitResponse,
	type WeirpackMeta,
} from '../protocol';
import { detectBrowserDialect } from './detectDialect';
import { createIdleTaskScheduler } from './idleTasks';

console.log('background is running');

// Discard obsolete base64 installs without reading their archive bytes.
void chrome.storage.local.remove(['weirpacks', 'weirpackMetadata']);

chrome.runtime.onInstalled.addListener((details) => {
	if (details.reason === chrome.runtime.OnInstalledReason.INSTALL) {
		chrome.runtime.setUninstallURL('https://writewithharper.com/uninstall-browser-extension');
		chrome.tabs.create({
			url: 'https://writewithharper.com/install-browser-extension',
		});
	}
});

chrome.runtime.onMessage.addListener((request, sender, sendResponse) => {
	handleRequest(request, sender).then(sendResponse);

	return true;
});

/** Read the current popup state and the tab that triggered it from storage. */
async function getReportTabState() {
	const result = await chrome.storage.local.get(['popupState', 'reportTabId']);
	return {
		popupPage: result.popupState?.page as string | undefined,
		reportTabId: result.reportTabId as number | undefined,
	};
}

/** Reset the popup back to the main page, clearing any in-progress report. */
async function clearReportState(): Promise<void> {
	await chrome.storage.local.set({ popupState: { page: 'main' } });
}

chrome.tabs.onActivated.addListener(async ({ tabId }) => {
	const { popupPage, reportTabId } = await getReportTabState();
	if (popupPage === 'report-error' && reportTabId !== tabId) {
		await clearReportState();
	}
});

chrome.tabs.onUpdated.addListener(async (tabId, changeInfo) => {
	if (!changeInfo.url) return;
	const { popupPage, reportTabId } = await getReportTabState();
	if (popupPage === 'report-error' && reportTabId === tabId) {
		await clearReportState();
	}
});

let linter: LocalLinter;
const backgroundTasks = createIdleTaskScheduler(() => linter.doBackgroundTasks(), 400);
const WEIRPACKS_KEY = 'installedWeirpackMetadata';
const linterStorageKeys = [
	'dialect',
	'ignoredLints',
	'lintConfig',
	WEIRPACKS_KEY,
	'userDictionary',
];
let linterHasPersistedState = false;
const defaultEnabledDomains = [
	'old.reddit.com',
	'sh.reddit.com',
	'www.reddit.com',
	'chatgpt.com',
	'www.perplexity.ai',
	'textarea.online',
	'textarea.org',
	'onlinenotepad.org',
	'webmail.porkbun.com',
	'mail.google.com',
	'trix-editor.org',
	'github.com',
	'linear.app',
	'messages.google.com',
	'blank.page',
	'blankpage.im',
	'froala.com',
	'playground.lexical.dev',
	'discord.com',
	'www.youtube.com',
	'www.instagram.com',
	'web.whatsapp.com',
	'outlook.live.com',
	'www.linkedin.com',
	'bsky.app',
	'pootlewriter.com',
	'www.tumblr.com',
	'dayone.me',
	'medium.com',
	'x.com',
	'www.notion.so',
	'hashnode.com',
	'www.slatejs.org',
	'localhost',
	'writewithharper.com',
	'prosemirror.net',
	'draftjs.org',
	'gitlab.com',
	'core.trac.wordpress.org',
	'write.ellipsus.com',
	'www.facebook.com',
	'www.upwork.com',
	'news.ycombinator.com',
	'classroom.google.com',
	'quilljs.com',
	'www.wattpad.com',
	'ckeditor.com',
	'app.slack.com',
	'openrouter.ai',
	'claude.ai',
	'docs.google.com',
	'gemini.google.com',
	'typst.app',
	'steamcommunity.com',
	'store.steampowered.com',
	'steampowered.com',
	'help.steampowered.com',
	'assistant.kagi.com',
	'spicychat.ai',
	'studio.novlr.org',
	'app.dabblewriter.com',
] as const;
const defaultEnabledDomainSet = new Set<string>(defaultEnabledDomains);

let linterReady = getDialect()
	.then(setDialect)
	.catch((err) => console.error('Failed to initialize linter:', err));
setInstalledOnIfMissing();

chrome.storage.onChanged.addListener((changes, areaName) => {
	if (areaName !== 'local') {
		return;
	}

	const resetLinter = linterStorageKeys.some((key) => {
		const change = changes[key];
		return change != null && change.oldValue !== undefined && change.newValue === undefined;
	});

	if (resetLinter) {
		linterReady = linterReady
			.then(async () => {
				await initializeLinter(await getDialect());
				linterHasPersistedState = false;
			})
			.catch((err) => console.error('Failed to reset linter:', err));
	}
});

/** Await this function to "wait" for the linter to boot up. */
async function ensureLinterReady() {
	await linterReady;
}

async function enableDefaultDomains() {
	for (const item of defaultEnabledDomains) {
		if (!(await isDomainSet(item))) {
			await setDomainEnable(item, true);
		}
	}
}

const defaultDomainsReady = enableDefaultDomains().catch((err) =>
	console.error('Failed to enable default domains:', err),
);

function handleRequest(message: Request, sender?: chrome.runtime.MessageSender): Promise<Response> {
	console.log(`Handling ${message.kind} request`);

	switch (message.kind) {
		case 'lint':
			return handleLint(message, sender);
		case 'getConfig':
			return handleGetConfig(message);
		case 'getStructuredConfig':
			return handleGetStructuredConfig();
		case 'setConfig':
			return handleSetConfig(message);
		case 'getLintDescriptions':
			return handleGetLintDescriptions(message);
		case 'setDialect':
			return handleSetDialect(message);
		case 'getDialect':
			return handleGetDialect(message);
		case 'getIsolateEnglish':
			return handleGetIsolateEnglish();
		case 'setIsolateEnglish':
			return handleSetIsolateEnglish(message);
		case 'getOpenSuggestionsOnHover':
			return chrome.storage.local.get({ openSuggestionsOnHover: false }).then((stored) => ({
				kind: 'getOpenSuggestionsOnHover',
				enabled: stored.openSuggestionsOnHover === true,
			}));
		case 'setOpenSuggestionsOnHover':
			return chrome.storage.local
				.set({ openSuggestionsOnHover: message.enabled === true })
				.then(createUnitResponse);
		case 'getDelay':
			return handleGetDelay(message);
		case 'setDelay':
			return handleSetDelay(message);
		case 'getDomainStatus':
			return handleGetDomainStatus(message);
		case 'setDomainStatus':
			return handleSetDomainStatus(message);
		case 'getConfiguredDomains':
			return handleGetConfiguredDomains();
		case 'setDefaultDomainsStatus':
			return handleSetDefaultDomainsStatus(message);
		case 'resetDomain':
			return handleResetDomain(message);
		case 'addToUserDictionary':
			return handleAddToUserDictionary(message);
		case 'clearIgnoredLints':
			return handleClearIgnoredLints();
		case 'ignoreLint':
			return handleIgnoreLint(message);
		case 'setDefaultStatus':
			return handleSetDefaultStatus(message);
		case 'getDefaultStatus':
			return handleGetDefaultStatus();
		case 'getEnabledDomains':
			return handleGetEnabledDomains();
		case 'getUserDictionary':
			return handleGetUserDictionary();
		case 'setUserDictionary':
			return handleSetUserDictionary(message);
		case 'getActivationKey':
			return handleGetActivationKey();
		case 'setActivationKey':
			return handleSetActivationKey(message);
		case 'getHotkey':
			return handleGetHotkey();
		case 'setHotkey':
			return handleSetHotkey(message);
		case 'openReportError':
			return handleOpenReportError(message, sender);
		case 'openOptions':
			chrome.runtime.openOptionsPage();
			return Promise.resolve(createUnitResponse());
		case 'postFormData':
			return handlePostFormData(message);
		case 'submitSuggestionAction':
			return handleSubmitSuggestionAction(message);
		case 'submitSuggestionFeedback':
			return handleSubmitSuggestionFeedback(message);
		case 'getInstalledOn':
			return handleGetInstalledOn(message);
		case 'getReviewed':
			return handleGetReviewed(message);
		case 'setReviewed':
			return handleSetReviewed(message);
		case 'getWeirpacks':
			return handleGetWeirpacks();
		case 'addWeirpack':
			return handleAddWeirpack(message, sender);
		case 'removeWeirpack':
			return handleRemoveWeirpack(message);
	}
}

/** Handle a request for linting. */
async function handleLint(
	req: LintRequest,
	sender?: chrome.runtime.MessageSender,
): Promise<LintResponse> {
	// Empty keepalive messages are not user activity.
	if (req.text.length > 0) backgroundTasks.cancel();
	await ensureLinterReady();
	await resetLinterIfPersistedStateWasCleared();

	// Keep the content-script keepalive ping cheap; empty requests should not hit inheritance or linting.
	if (req.text.length === 0) {
		return { kind: 'lints', lints: {} };
	}

	if (!(await shouldLintForRequest(req, sender))) {
		backgroundTasks.schedule();
		return { kind: 'lints', lints: {} };
	}

	const isolateEnglish = req.options?.isolateEnglish === true || (await getIsolateEnglish());
	const grouped = await linter.organizedLints(req.text, { ...req.options, isolateEnglish });
	const unpackedEntries = await Promise.all(
		Object.entries(grouped).map(async ([source, lints]) => {
			const unpacked = await Promise.all(lints.map((lint) => unpackLint(req.text, lint, linter)));

			// Free the lints
			lints.forEach((l) => {
				l.free();
			});

			return [source, unpacked] as const;
		}),
	);
	const unpackedBySource = Object.fromEntries(unpackedEntries) as UnpackedLintGroups;
	backgroundTasks.schedule();
	return { kind: 'lints', lints: unpackedBySource };
}

async function resetLinterIfPersistedStateWasCleared(): Promise<void> {
	if (!linterHasPersistedState) {
		return;
	}

	const stored = await chrome.storage.local.get(linterStorageKeys);
	const hasStoredLinterState = linterStorageKeys.some((key) => stored[key] !== undefined);
	if (!hasStoredLinterState) {
		await initializeLinter(await getDialect());
		linterHasPersistedState = false;
	}
}

async function shouldLintForRequest(
	req: LintRequest,
	sender?: chrome.runtime.MessageSender,
): Promise<boolean> {
	if (await enabledForDomain(req.domain)) {
		return true;
	}

	if (await isDomainSet(req.domain)) {
		return false;
	}

	const parentDomain = getParentDomain(sender);
	if (parentDomain == null || parentDomain === req.domain) {
		return false;
	}

	return await enabledForDomain(parentDomain);
}

function getParentDomain(sender?: chrome.runtime.MessageSender): string | null {
	const url = sender?.tab?.url;
	if (url == null) {
		return null;
	}

	try {
		return new URL(url).hostname;
	} catch {
		return null;
	}
}

async function handleGetConfig(_req: GetConfigRequest): Promise<GetConfigResponse> {
	await ensureLinterReady();
	return { kind: 'getConfig', config: await getLintConfig() };
}

async function handleGetStructuredConfig(): Promise<GetStructuredConfigResponse> {
	await ensureLinterReady();
	return {
		kind: 'getStructuredConfig',
		config: JSON.parse(await linter.getStructuredLintConfigJSON()),
	};
}

async function handleSetConfig(req: SetConfigRequest): Promise<UnitResponse> {
	await ensureLinterReady();
	await setLintConfig(req.config);

	return createUnitResponse();
}

async function handleSetDialect(req: SetDialectRequest): Promise<UnitResponse> {
	await setDialect(req.dialect);

	return createUnitResponse();
}

async function handleGetDialect(_req: GetDialectRequest): Promise<GetDialectResponse> {
	return { kind: 'getDialect', dialect: await getDialect() };
}

async function handleGetIsolateEnglish(): Promise<GetIsolateEnglishResponse> {
	return { kind: 'getIsolateEnglish', isolateEnglish: await getIsolateEnglish() };
}

async function handleSetIsolateEnglish(req: SetIsolateEnglishRequest): Promise<UnitResponse> {
	await setIsolateEnglish(req.isolateEnglish);

	return createUnitResponse();
}

async function handleGetDelay(_req: GetDelayRequest): Promise<GetDelayResponse> {
	return { kind: 'getDelay', delay: await getDelay() };
}

async function handleSetDelay(req: SetDelayRequest): Promise<UnitResponse> {
	await setDelay(req.delay);

	return createUnitResponse();
}

/** Reset ignored suggestions globally and acknowledge only after the reset is saved. */
async function handleClearIgnoredLints(): Promise<ClearIgnoredLintsResponse> {
	try {
		await ensureLinterReady();
		await linter.clearIgnoredLints();
		await setIgnoredLints(await linter.exportIgnoredLints());
		return { kind: 'clearIgnoredLints', success: true };
	} catch (error) {
		console.error('Failed to clear ignored suggestions:', error);
		return { kind: 'clearIgnoredLints', success: false };
	}
}

async function handleIgnoreLint(req: IgnoreLintRequest): Promise<UnitResponse> {
	await ensureLinterReady();
	await linter.ignoreLintHash(BigInt(req.contextHash));
	await setIgnoredLints(await linter.exportIgnoredLints());

	return createUnitResponse();
}

async function handleGetDefaultStatus(): Promise<GetDefaultStatusResponse> {
	return {
		kind: 'getDefaultStatus',
		enabled: await enabledByDefault(),
	};
}

async function handleGetEnabledDomains(): Promise<GetEnabledDomainsResponse> {
	await defaultDomainsReady;
	const domains = [
		...new Set(
			(await getStoredDomainStatuses())
				.filter((domain) => domain.enabled)
				.map((domain) => stripWww(domain.domain)),
		),
	].sort();

	return { kind: 'getEnabledDomains', domains };
}

async function handleGetDomainStatus(
	req: GetDomainStatusRequest,
): Promise<GetDomainStatusResponse> {
	return {
		kind: 'getDomainStatus',
		domain: req.domain,
		enabled: await enabledForDomain(req.domain),
	};
}

async function handleGetConfiguredDomains(): Promise<GetConfiguredDomainsResponse> {
	await defaultDomainsReady;

	// Non-default overrides, deduped so a legacy `www.` key can't shadow the canonical one.
	const stored = await getStoredDomainStatuses();
	const bareStoredKeys = new Set(
		stored.map(({ domain }) => domain).filter((domain) => !domain.startsWith('www.')),
	);
	const customByDomain = new Map<string, boolean>();
	for (const { domain, enabled } of stored) {
		const normalized = stripWww(domain);
		if (isDefaultDomain(normalized)) {
			continue;
		}
		if (domain.startsWith('www.') && bareStoredKeys.has(normalized)) {
			continue;
		}
		if (!customByDomain.has(normalized)) {
			customByDomain.set(normalized, enabled);
		}
	}

	const defaultDomains = await Promise.all(
		defaultEnabledDomains.map(async (domain) => ({
			domain,
			enabled: await enabledForDomain(domain),
			isDefault: true,
		})),
	);

	const customDomains = [...customByDomain.entries()]
		.map(([domain, enabled]) => ({ domain, enabled, isDefault: false }))
		.sort((a, b) => a.domain.localeCompare(b.domain));

	return {
		kind: 'getConfiguredDomains',
		domains: [...defaultDomains, ...customDomains],
	};
}

async function handleSetDomainStatus(
	req: SetDomainStatusRequest,
): Promise<SetDomainStatusResponse> {
	await defaultDomainsReady;
	const changed = await setDomainEnable(req.domain, req.enabled, req.overrideValue);

	return { kind: 'setDomainStatus', changed };
}

async function handleSetDefaultDomainsStatus(
	req: SetDefaultDomainsStatusRequest,
): Promise<UnitResponse> {
	await defaultDomainsReady;
	await chrome.storage.local.set(
		Object.fromEntries(
			defaultEnabledDomains.map((domain) => [formatDomainKey(stripWww(domain)), req.enabled]),
		),
	);

	return createUnitResponse();
}

async function handleResetDomain(req: ResetDomainRequest): Promise<UnitResponse> {
	await defaultDomainsReady;
	const domain = stripWww(req.domain);
	await chrome.storage.local.remove([formatDomainKey(domain), formatDomainKey(`www.${domain}`)]);

	return createUnitResponse();
}

async function handleSetDefaultStatus(req: SetDefaultStatusRequest): Promise<UnitResponse> {
	await setDefaultEnable(req.enabled);

	return createUnitResponse();
}

async function handleGetLintDescriptions(
	_req: GetLintDescriptionsRequest,
): Promise<GetLintDescriptionsResponse> {
	await ensureLinterReady();
	return {
		kind: 'getLintDescriptions',
		descriptions: await linter.getLintDescriptionsHTML(),
	};
}

async function handleSetUserDictionary(req: SetUserDictionaryRequest): Promise<UnitResponse> {
	await ensureLinterReady();
	await resetDictionary();
	await addToDictionary(req.words);

	return createUnitResponse();
}

async function handleAddToUserDictionary(req: AddToUserDictionaryRequest): Promise<UnitResponse> {
	await ensureLinterReady();
	await addToDictionary(req.words);

	return createUnitResponse();
}

async function handleGetUserDictionary(): Promise<GetUserDictionaryResponse> {
	const dict = await getUserDictionary();

	return { kind: 'getUserDictionary', words: dict };
}

async function handleGetActivationKey(): Promise<GetActivationKeyResponse> {
	const key = await getActivationKey();

	return { kind: 'getActivationKey', key };
}

async function handleSetActivationKey(req: SetActivationKeyRequest): Promise<UnitResponse> {
	if (!Object.values(ActivationKey).includes(req.key)) {
		throw new Error(`Invalid activation key: ${req.key}`);
	}
	await setActivationKey(req.key);

	return createUnitResponse();
}

async function handleGetHotkey(): Promise<GetHotkeyResponse> {
	const hotkey = await getHotkey();

	return { kind: 'getHotkey', hotkey };
}

async function handleSetHotkey(req: SetHotkeyRequest): Promise<UnitResponse> {
	// Create a plain object to avoid proxy cloning issues
	const hotkey = {
		modifiers: [...req.hotkey.modifiers],
		key: req.hotkey.key,
	};
	await setHotkey(hotkey);

	return createUnitResponse();
}

async function handleOpenReportError(
	req: OpenReportErrorRequest,
	sender?: chrome.runtime.MessageSender,
): Promise<UnitResponse> {
	const popupState: PopupState = {
		page: 'report-error',
		example: req.example,
		rule_id: req.rule_id,
		feedback: req.feedback,
	};

	await chrome.storage.local.set({ popupState, reportTabId: sender?.tab?.id });

	if (chrome.action?.openPopup) {
		try {
			await chrome.action.openPopup();
		} catch (error) {
			console.error('Failed to open popup for report error', error);
		}
	}

	return createUnitResponse();
}

async function handlePostFormData(req: PostFormDataRequest): Promise<PostFormDataResponse> {
	const formData = new FormData();
	for (const [key, value] of Object.entries(req.formData)) {
		formData.append(key, value);
	}

	try {
		const response = await fetch(req.url, {
			method: 'POST',
			body: formData,
		});

		return { kind: 'postFormData', success: response.ok };
	} catch (error) {
		console.error('Failed to post form data', error);
		return { kind: 'postFormData', success: false };
	}
}

/** Fingerprint the original archive bytes, not its filename or Base64 representation. */
async function hashWeirpack(bytes: BufferSource): Promise<string> {
	const digest = await crypto.subtle.digest('SHA-256', bytes);
	return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** Build the fields shared by both suggestion analytics requests. */
async function suggestionMetadata(
	ruleId: string,
	commit: string,
	context: unknown,
): Promise<FormData> {
	const packs = await getStoredWeirpacks();
	const hashes = await Promise.all(
		packs.map(async ({ id }) => hashWeirpack(await readInstalledWeirpack(id))),
	);
	const body = new FormData();
	body.set('rule_id', ruleId);
	body.set('commit_hash', commit);
	body.set('weirpack_hashes', JSON.stringify(hashes.sort()));
	if (__SUGGESTION_FEEDBACK__?.includeContext && typeof context === 'string' && context.trim()) {
		body.set('context', context);
	}
	return body;
}

async function postSuggestionAnalytics(
	endpoint: 'suggestion-feedback' | 'suggestion-action',
	body: FormData,
): Promise<boolean> {
	const response = await fetch(`https://writewithharper.com/api/${endpoint}`, {
		method: 'POST',
		body,
		credentials: 'omit',
		redirect: 'error',
	});
	return response.ok;
}

async function handleSubmitSuggestionAction(
	req: SubmitSuggestionActionRequest,
): Promise<SubmitSuggestionActionResponse> {
	const kind = 'submitSuggestionAction';
	const { ruleId, action } = req;
	if (
		!__SUGGESTION_FEEDBACK__?.suggestionActionsEnabled ||
		typeof ruleId !== 'string' ||
		!ruleId.trim() ||
		!Object.values(SuggestionAction).includes(action)
	)
		return { kind, success: false };

	try {
		const body = await suggestionMetadata(ruleId, __SUGGESTION_FEEDBACK__.commit, req.context);
		body.set('action', action);
		return { kind, success: await postSuggestionAnalytics('suggestion-action', body) };
	} catch {
		return { kind, success: false };
	}
}

/** Send only the disclosed metadata and the feedback fields reviewed before submission. */
async function handleSubmitSuggestionFeedback(
	req: SubmitSuggestionFeedbackRequest,
): Promise<SubmitSuggestionFeedbackResponse> {
	const kind = 'submitSuggestionFeedback';
	const { ruleId, rating, comment } = req;
	if (
		!__SUGGESTION_FEEDBACK__?.starRatingOdds ||
		typeof ruleId !== 'string' ||
		!ruleId.trim() ||
		!Number.isInteger(rating) ||
		rating < 1 ||
		rating > 5 ||
		typeof comment !== 'string'
	)
		return { kind, success: false };

	try {
		const body = await suggestionMetadata(ruleId, __SUGGESTION_FEEDBACK__.commit, req.context);
		body.set('rating', String(rating));
		const trimmedComment = comment.trim();
		if (trimmedComment) body.set('comment', trimmedComment);
		return { kind, success: await postSuggestionAnalytics('suggestion-feedback', body) };
	} catch {
		return { kind, success: false };
	}
}

async function handleGetInstalledOn(_req: GetInstalledOnRequest): Promise<GetInstalledOnResponse> {
	await setInstalledOnIfMissing();
	return { kind: 'getInstalledOn', installedOn: await getInstalledOn() };
}

async function handleGetReviewed(_req: GetReviewedRequest): Promise<GetReviewedResponse> {
	return { kind: 'getReviewed', reviewed: await getReviewed() };
}

async function handleSetReviewed(req: SetReviewedRequest): Promise<UnitResponse> {
	await setReviewed(req.reviewed);
	return createUnitResponse();
}

async function handleGetWeirpacks(): Promise<GetWeirpacksResponse> {
	return { kind: 'getWeirpacks', weirpacks: await getStoredWeirpacks() };
}

async function handleAddWeirpack(
	req: AddWeirpackRequest,
	sender?: chrome.runtime.MessageSender,
): Promise<AddWeirpackResponse> {
	try {
		if (req.uploadId !== undefined) {
			if (
				sender?.id !== chrome.runtime.id ||
				sender.url !== chrome.runtime.getURL('options.html')
			) {
				throw new Error('Only the options page can transfer a staged Weirpack.');
			}
			await installStagedWeirpack(req.filename, req.uploadId);
		} else {
			await installWeirpack(req.filename, new Blob([Uint8Array.from(req.bytes)]));
		}
		return { kind: 'addWeirpack', success: true };
	} catch (error) {
		return { kind: 'addWeirpack', success: false, error: String(error) };
	}
}

/** Read the staged archive and delete its row after the installation attempt. */
async function installStagedWeirpack(filename: string, id: string): Promise<void> {
	try {
		const file = await withUploadStore('readonly', (store) => store.get(id));
		if (!(file instanceof Blob)) throw new Error('Staged Weirpack not found.');
		await installWeirpack(filename, file);
	} finally {
		await deleteUpload(id);
	}
}

async function installWeirpack(filename: string, file: Blob): Promise<void> {
	await ensureLinterReady();
	const bytes = new Uint8Array(await file.arrayBuffer());
	const failures = await linter.loadWeirpackFromBytes(bytes);
	if (failures !== undefined) {
		throw new Error(
			`This Weirpack has failing tests (${Object.keys(failures).length} rule(s) failed) and was not loaded.`,
		);
	}

	const manifest = unpackWeirpackBytes(bytes).manifest;
	const candidateName = manifest.name;
	const candidateVersion = manifest.version;
	const name =
		typeof candidateName === 'string' && candidateName.trim().length > 0
			? candidateName.trim()
			: filename;
	const version =
		typeof candidateVersion === 'string' && candidateVersion.trim().length > 0
			? candidateVersion.trim()
			: null;

	await persistWeirpack(file, {
		id: crypto.randomUUID(),
		name,
		filename,
		version,
		installedAt: new Date().toISOString(),
	});
}

async function handleRemoveWeirpack(req: RemoveWeirpackRequest): Promise<UnitResponse> {
	await ensureLinterReady();
	const current = await getStoredWeirpacks();
	const next = current.filter((item) => item.id !== req.id);
	await setStoredWeirpacks(next);
	await withWeirpackStore('installed', 'readwrite', (store) => store.delete(req.id));

	await initializeLinter(await linter.getDialect());
	return createUnitResponse();
}

/** Set the lint configuration inside the global `linter` and in permanent storage. */
async function setLintConfig(lintConfig: LintConfig): Promise<void> {
	await linter.setLintConfig(lintConfig);
	linterHasPersistedState = true;

	const json = await linter.getLintConfigAsJSON();

	await chrome.storage.local.set({ lintConfig: json });
}

/** Get the lint configuration from permanent storage. */
async function getLintConfig(): Promise<LintConfig> {
	const json = await linter.getLintConfigAsJSON();
	const resp = await chrome.storage.local.get({ lintConfig: json });
	return JSON.parse(resp.lintConfig);
}

/** Update the linter's ignored suggestions and save them to permanent storage. */
async function setIgnoredLints(state: string): Promise<void> {
	await linter.importIgnoredLints(state);
	linterHasPersistedState = true;

	const json = await linter.exportIgnoredLints();

	await chrome.storage.local.set({ ignoredLints: json });
}

/** Get the ignored lint state from permanent storage. */
async function getIgnoredLints(): Promise<string> {
	const state = await linter.exportIgnoredLints();
	const resp = await chrome.storage.local.get({ ignoredLints: state });
	return resp.ignoredLints;
}

async function getDialect(): Promise<Dialect> {
	const resp = await chrome.storage.local.get('dialect');

	// If user hasn't set a dialect, try to detect from browser language
	if (resp.dialect === undefined) {
		return detectBrowserDialect();
	}

	return resp.dialect;
}

async function getIsolateEnglish(): Promise<boolean> {
	const resp = await chrome.storage.local.get({ isolateEnglish: false });
	return resp.isolateEnglish === true;
}

async function setIsolateEnglish(isolateEnglish: boolean): Promise<void> {
	await chrome.storage.local.set({ isolateEnglish });
}

async function getActivationKey(): Promise<ActivationKey> {
	const resp = await chrome.storage.local.get({
		activationKey: ActivationKey.Off,
	});
	return resp.activationKey;
}

async function getHotkey(): Promise<Hotkey> {
	const resp = await chrome.storage.local.get({
		hotkey: { modifiers: ['Ctrl'], key: 'e' },
	});
	return resp.hotkey;
}

async function setActivationKey(key: ActivationKey) {
	await chrome.storage.local.set({ activationKey: key });
}

async function setHotkey(hotkey: Hotkey) {
	await chrome.storage.local.set({ hotkey: hotkey });
}

async function initializeLinter(dialect: Dialect) {
	backgroundTasks.cancel();
	if (linter != null) {
		await linter.dispose();
	}

	linter = new LocalLinter({
		binary: createBinaryModuleFromUrl(chrome.runtime.getURL('./wasm/harper_wasm_bg.wasm')),
		dialect,
	});

	await Promise.all([
		getIgnoredLints().then((i) => linter.importIgnoredLints(i)),
		getUserDictionary().then((u) => linter.importWords(u)),
		getLintConfig().then((c) => linter.setLintConfig(c)),
		loadStoredWeirpacksIntoLinter(),
	]);

	await linter.setup();
}

async function setDialect(dialect: Dialect) {
	linterHasPersistedState = true;
	await chrome.storage.local.set({ dialect });
	await initializeLinter(dialect);
}

async function setDelay(delay: number) {
	const normalizedDelay = Number.isFinite(delay) ? Math.max(0, Math.trunc(delay)) : 0;
	await chrome.storage.local.set({ delay: normalizedDelay });
}

async function getDelay(): Promise<number> {
	const resp = await chrome.storage.local.get({ delay: 0 });
	const { delay } = resp;

	return typeof delay === 'number' && Number.isFinite(delay) && delay >= 0 ? delay : 0;
}

/** Format the key to be used in local storage to store domain status. */
function formatDomainKey(domain: string): string {
	return `domainStatus ${domain}`;
}

/** Storage keys use `www.`-stripped hostnames. */
function stripWww(domain: string): string {
	return domain.replace(/^www\./, '');
}

async function getStoredDomainStatuses(): Promise<Array<{ domain: string; enabled: boolean }>> {
	const all = await chrome.storage.local.get();
	const prefix = formatDomainKey(''); // yields 'domainStatus '

	return Object.entries(all)
		.filter(([key, value]) => typeof value === 'boolean' && key.startsWith(prefix))
		.map(([key, enabled]) => ({
			domain: key.substring(prefix.length),
			enabled: enabled as boolean,
		}))
		.sort((a, b) => a.domain.localeCompare(b.domain));
}

/**
 * Try the canonical key first, then the legacy `www.` key, for either hostname.
 */
function getDomainLookupCandidates(domain: string): string[] {
	const bare = stripWww(domain);
	return [bare, `www.${bare}`];
}

/** True if the domain is a bundled default or a `www.`-stripped alias of one. */
function isDefaultDomain(domain: string): boolean {
	const bare = stripWww(domain);
	return defaultEnabledDomainSet.has(bare) || defaultEnabledDomainSet.has(`www.${bare}`);
}

/**
 * Looks up a domain-specific enable/disable setting in local storage.
 * The lookup is normalized through `getDomainLookupCandidates` so we can try
 * both the exact hostname and a `www.`-stripped variant when sites are stored
 * under either form. Returns `undefined` when no stored override exists.
 */
async function getStoredDomainStatus(domain: string): Promise<boolean | undefined> {
	const candidates = getDomainLookupCandidates(domain);
	const response = await chrome.storage.local.get(candidates.map(formatDomainKey));

	for (const candidate of candidates) {
		const value = response[formatDomainKey(candidate)];
		if (typeof value === 'boolean') {
			return value;
		}
	}

	return undefined;
}

/** Check if Harper has been enabled for a given domain. */
async function enabledForDomain(domain: string): Promise<boolean> {
	const stored = await getStoredDomainStatus(domain);
	if (stored !== undefined) {
		return stored;
	}

	if (isDefaultDomain(domain)) {
		return true;
	}

	return await enabledByDefault();
}

/** Set whether Harper is enabled for a given domain.
 *
 * @param overrideValue dictates whether this should override a previous setting.
 * @returns whether the effective enable/disable state changed.
 * */
async function setDomainEnable(
	domain: string,
	status: boolean,
	overrideValue = true,
): Promise<boolean> {
	let shouldSet = !(await isDomainSet(domain));

	if (overrideValue) {
		shouldSet = true;
	}

	if (!shouldSet) {
		return false;
	}

	const changed = (await enabledForDomain(domain)) !== status;
	await chrome.storage.local.set({ [formatDomainKey(stripWww(domain))]: status });

	return changed;
}

/** Set whether Harper is enabled by default. */
async function setDefaultEnable(status: boolean) {
	await chrome.storage.local.set({ defaultEnable: status });
}

/** Check if Harper has been enabled by default. */
async function enabledByDefault(): Promise<boolean> {
	const req = await chrome.storage.local.get({ defaultEnable: false });
	return req.defaultEnable;
}

/** Check whether Harper's state has been set for a given domain. */
async function isDomainSet(domain: string): Promise<boolean> {
	return (await getStoredDomainStatus(domain)) !== undefined;
}

/** Reset the persistent user dictionary. */
async function resetDictionary(): Promise<void> {
	await chrome.storage.local.set({ userDictionary: null });

	await initializeLinter(await linter.getDialect());
}

/** Add words to the persistent user dictionary. */
async function addToDictionary(words: string[]): Promise<void> {
	const exported = await linter.exportWords();
	exported.push(...words);
	linterHasPersistedState = true;

	await Promise.all([
		linter.importWords(exported),
		chrome.storage.local.set({ userDictionary: exported }),
	]);
}

/** Grab the user dictionary from persistent storage. */
async function getUserDictionary(): Promise<string[]> {
	const resp = await chrome.storage.local.get({ userDictionary: [] });
	// `resetDictionary` stores null, which the default above does not replace.
	return resp.userDictionary ?? [];
}

/** Record the date the extension was installed, if it's missing. */
async function setInstalledOnIfMissing(): Promise<void> {
	const current = await getInstalledOn();
	if (current !== null) {
		return;
	}

	const installedOn = new Date().toISOString();
	await chrome.storage.local.set({ installedOn });
}

async function getInstalledOn(): Promise<string | null> {
	const resp = await chrome.storage.local.get({ installedOn: null });
	return resp.installedOn;
}

async function getReviewed(): Promise<boolean> {
	const resp = await chrome.storage.local.get({ reviewed: false });
	return Boolean(resp.reviewed);
}

async function setReviewed(reviewed: boolean): Promise<void> {
	await chrome.storage.local.set({ reviewed });
}

/** Commit the archive before publishing its metadata. Delete it if publication fails. */
async function persistWeirpack(file: Blob, meta: WeirpackMeta): Promise<void> {
	await withWeirpackStore('installed', 'readwrite', (store) => store.add(file, meta.id));
	try {
		await setStoredWeirpacks([...(await getStoredWeirpacks()), meta]);
	} catch (error) {
		await withWeirpackStore('installed', 'readwrite', (store) => store.delete(meta.id));
		throw error;
	}
}

async function setStoredWeirpacks(weirpacks: WeirpackMeta[]): Promise<void> {
	linterHasPersistedState = true;
	await chrome.storage.local.set({
		[WEIRPACKS_KEY]: weirpacks,
	});
}

async function getStoredWeirpacks(): Promise<WeirpackMeta[]> {
	const response = await chrome.storage.local.get({
		[WEIRPACKS_KEY]: [] as WeirpackMeta[],
	});
	const value = response[WEIRPACKS_KEY];
	return Array.isArray(value) ? value : [];
}

async function readInstalledWeirpack(id: string): Promise<ArrayBuffer> {
	const file = await withWeirpackStore('installed', 'readonly', (store) => store.get(id));
	if (!(file instanceof Blob)) throw new Error('Installed Weirpack not found.');
	return file.arrayBuffer();
}

async function loadStoredWeirpacksIntoLinter(): Promise<void> {
	const weirpacks = await getStoredWeirpacks();
	for (const weirpack of weirpacks) {
		try {
			const failures = await linter.loadWeirpackFromBytes(
				new Uint8Array(await readInstalledWeirpack(weirpack.id)),
			);
			if (failures !== undefined) {
				console.error(`Stored Weirpack ${weirpack.name} failed tests`, failures);
			}
		} catch (error) {
			console.error(`Failed to load stored Weirpack ${weirpack.name}`, error);
		}
	}
}
