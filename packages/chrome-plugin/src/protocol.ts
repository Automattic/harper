import type { Dialect, LintConfig, LintOptions, StructuredLintConfig } from 'harper.js';
import type { UnpackedLintGroups } from 'lint-framework';

export type Request =
	| LintRequest
	| GetConfigRequest
	| GetStructuredConfigRequest
	| SetConfigRequest
	| GetLintDescriptionsRequest
	| SetDialectRequest
	| GetDialectRequest
	| GetIsolateEnglishRequest
	| SetIsolateEnglishRequest
	| GetOpenSuggestionsOnHoverRequest
	| SetOpenSuggestionsOnHoverRequest
	| GetDelayRequest
	| SetDelayRequest
	| SetDomainStatusRequest
	| GetConfiguredDomainsRequest
	| SetDefaultDomainsStatusRequest
	| ResetDomainRequest
	| SetDefaultStatusRequest
	| GetDomainStatusRequest
	| GetDefaultStatusRequest
	| GetEnabledDomainsRequest
	| AddToUserDictionaryRequest
	| SetUserDictionaryRequest
	| IgnoreLintRequest
	| ClearIgnoredLintsRequest
	| GetUserDictionaryRequest
	| GetActivationKeyRequest
	| SetActivationKeyRequest
	| GetHotkeyRequest
	| SetHotkeyRequest
	| OpenOptionsRequest
	| GetInstalledOnRequest
	| GetReviewedRequest
	| SetReviewedRequest
	| OpenReportErrorRequest
	| PostFormDataRequest
	| GetWeirpacksRequest
	| AddWeirpackRequest
	| RemoveWeirpackRequest;

export type Response =
	| LintResponse
	| GetConfigResponse
	| GetStructuredConfigResponse
	| UnitResponse
	| ClearIgnoredLintsResponse
	| GetLintDescriptionsResponse
	| GetDialectResponse
	| GetIsolateEnglishResponse
	| GetOpenSuggestionsOnHoverResponse
	| GetDelayResponse
	| GetDomainStatusResponse
	| SetDomainStatusResponse
	| GetConfiguredDomainsResponse
	| GetDefaultStatusResponse
	| GetEnabledDomainsResponse
	| GetUserDictionaryResponse
	| GetHotkeyResponse
	| GetActivationKeyResponse
	| GetInstalledOnResponse
	| GetReviewedResponse
	| PostFormDataResponse
	| GetWeirpacksResponse;

export type LintRequest = {
	kind: 'lint';
	domain: string;
	text: string;
	options?: LintOptions;
};

export type LintResponse = {
	kind: 'lints';
	lints: UnpackedLintGroups;
};

export type GetConfigRequest = {
	kind: 'getConfig';
};

export type GetConfigResponse = {
	kind: 'getConfig';
	config: LintConfig;
};

export type GetStructuredConfigRequest = {
	kind: 'getStructuredConfig';
};

export type GetStructuredConfigResponse = {
	kind: 'getStructuredConfig';
	config: StructuredLintConfig;
};

export type SetConfigRequest = {
	kind: 'setConfig';
	config: LintConfig;
};

export type SetDialectRequest = {
	kind: 'setDialect';
	dialect: Dialect;
};

export type GetOpenSuggestionsOnHoverRequest = {
	kind: 'getOpenSuggestionsOnHover';
};

export type SetOpenSuggestionsOnHoverRequest = {
	kind: 'setOpenSuggestionsOnHover';
	enabled: boolean;
};

export type GetOpenSuggestionsOnHoverResponse = {
	kind: 'getOpenSuggestionsOnHover';
	enabled: boolean;
};

export type GetDelayRequest = {
	kind: 'getDelay';
};

export type GetDelayResponse = {
	kind: 'getDelay';
	delay: number;
};

export type SetDelayRequest = {
	kind: 'setDelay';
	delay: number;
};

export type GetLintDescriptionsRequest = {
	kind: 'getLintDescriptions';
};

export type GetLintDescriptionsResponse = {
	kind: 'getLintDescriptions';
	descriptions: Record<string, string>;
};

export type GetDialectRequest = {
	kind: 'getDialect';
};

export type GetDialectResponse = {
	kind: 'getDialect';
	dialect: Dialect;
};

export type GetIsolateEnglishRequest = {
	kind: 'getIsolateEnglish';
};

export type GetIsolateEnglishResponse = {
	kind: 'getIsolateEnglish';
	isolateEnglish: boolean;
};

export type SetIsolateEnglishRequest = {
	kind: 'setIsolateEnglish';
	isolateEnglish: boolean;
};

export type GetDomainStatusRequest = {
	kind: 'getDomainStatus';
	domain: string;
};

export type GetDomainStatusResponse = {
	kind: 'getDomainStatus';
	domain: string;
	enabled: boolean;
};

export type DomainStatus = {
	domain: string;
	enabled: boolean;
	isDefault: boolean;
};

export type GetConfiguredDomainsRequest = {
	kind: 'getConfiguredDomains';
};

export type GetConfiguredDomainsResponse = {
	kind: 'getConfiguredDomains';
	domains: DomainStatus[];
};

export type GetDefaultStatusRequest = {
	kind: 'getDefaultStatus';
};

export type GetDefaultStatusResponse = {
	kind: 'getDefaultStatus';
	enabled: boolean;
};

export type GetEnabledDomainsRequest = {
	kind: 'getEnabledDomains';
};

export type GetEnabledDomainsResponse = {
	kind: 'getEnabledDomains';
	domains: string[];
};

export type SetDomainStatusRequest = {
	kind: 'setDomainStatus';
	domain: string;
	enabled: boolean;
	/** Dictates whether this should override a previous setting. */
	overrideValue: boolean;
};

export type SetDomainStatusResponse = {
	kind: 'setDomainStatus';
	/** Whether the effective enable/disable state actually changed. */
	changed: boolean;
};

export type SetDefaultDomainsStatusRequest = {
	kind: 'setDefaultDomainsStatus';
	enabled: boolean;
};

export type ResetDomainRequest = {
	kind: 'resetDomain';
	domain: string;
};

export type SetDefaultStatusRequest = {
	kind: 'setDefaultStatus';
	enabled: boolean;
};

export type AddToUserDictionaryRequest = {
	kind: 'addToUserDictionary';
	words: string[];
};

export type SetUserDictionaryRequest = {
	kind: 'setUserDictionary';
	words: string[];
};

export type GetUserDictionaryRequest = {
	kind: 'getUserDictionary';
};

export type GetUserDictionaryResponse = {
	kind: 'getUserDictionary';
	words: string[];
};

export type GetInstalledOnRequest = {
	kind: 'getInstalledOn';
};

export type GetInstalledOnResponse = {
	kind: 'getInstalledOn';
	installedOn: string | null;
};

export type GetReviewedRequest = {
	kind: 'getReviewed';
};

export type GetReviewedResponse = {
	kind: 'getReviewed';
	reviewed: boolean;
};

export type SetReviewedRequest = {
	kind: 'setReviewed';
	reviewed: boolean;
};

/** Clear ignored suggestions across all websites without changing other settings. */
export type ClearIgnoredLintsRequest = {
	kind: 'clearIgnoredLints';
};

export type ClearIgnoredLintsResponse = {
	kind: 'clearIgnoredLints';
	success: boolean;
};

export type IgnoreLintRequest = {
	kind: 'ignoreLint';
	contextHash: string;
};

/** Similar to returning void. */
export type UnitResponse = {
	kind: 'unit';
};

export function createUnitResponse(): UnitResponse {
	return { kind: 'unit' };
}

export enum ActivationKey {
	Off = 'off',
	Shift = 'shift',
	Control = 'control',
}

export type GetActivationKeyRequest = {
	kind: 'getActivationKey';
};

export type GetHotkeyRequest = {
	kind: 'getHotkey';
};

export type GetActivationKeyResponse = {
	kind: 'getActivationKey';
	key: ActivationKey;
};

export type PostFormDataResponse = {
	kind: 'postFormData';
	success: boolean;
};

export type SetActivationKeyRequest = {
	kind: 'setActivationKey';
	key: ActivationKey;
};

export type OpenOptionsRequest = {
	kind: 'openOptions';
};

export type GetHotkeyResponse = {
	kind: 'getHotkey';
	hotkey: Hotkey;
};

export type SetHotkeyRequest = {
	kind: 'setHotkey';
	hotkey: Hotkey;
};

export type Modifier = 'Ctrl' | 'Shift' | 'Alt';

export type Hotkey = {
	modifiers: Modifier[];
	key: string;
};
export type OpenReportErrorRequest = {
	kind: 'openReportError';
	example: string;
	rule_id: string;
	feedback: string;
};

export type PostFormDataRequest = {
	kind: 'postFormData';
	url: string;
	formData: Record<string, string>;
};

export type WeirpackMeta = {
	id: string;
	name: string;
	filename: string;
	version: string | null;
	installedAt: string;
};

export type GetWeirpacksRequest = {
	kind: 'getWeirpacks';
};

export type GetWeirpacksResponse = {
	kind: 'getWeirpacks';
	weirpacks: WeirpackMeta[];
};

export type AddWeirpackRequest = {
	kind: 'addWeirpack';
	filename: string;
	bytes: number[];
};

export type RemoveWeirpackRequest = {
	kind: 'removeWeirpack';
	id: string;
};

export type ErrorResponse = {
	kind: 'error';
	message: string;
};

export type TransportResponse = Response | ErrorResponse;

type ResponseByRequestKind = {
	lint: LintResponse;
	getConfig: GetConfigResponse;
	getStructuredConfig: GetStructuredConfigResponse;
	setConfig: UnitResponse;
	getLintDescriptions: GetLintDescriptionsResponse;
	setDialect: UnitResponse;
	getDialect: GetDialectResponse;
	getIsolateEnglish: GetIsolateEnglishResponse;
	setIsolateEnglish: UnitResponse;
	getOpenSuggestionsOnHover: GetOpenSuggestionsOnHoverResponse;
	setOpenSuggestionsOnHover: UnitResponse;
	getDelay: GetDelayResponse;
	setDelay: UnitResponse;
	setDomainStatus: SetDomainStatusResponse;
	getConfiguredDomains: GetConfiguredDomainsResponse;
	setDefaultDomainsStatus: UnitResponse;
	resetDomain: UnitResponse;
	setDefaultStatus: UnitResponse;
	getDomainStatus: GetDomainStatusResponse;
	getDefaultStatus: GetDefaultStatusResponse;
	getEnabledDomains: GetEnabledDomainsResponse;
	addToUserDictionary: UnitResponse;
	setUserDictionary: UnitResponse;
	ignoreLint: UnitResponse;
	clearIgnoredLints: ClearIgnoredLintsResponse;
	getUserDictionary: GetUserDictionaryResponse;
	getActivationKey: GetActivationKeyResponse;
	setActivationKey: UnitResponse;
	getHotkey: GetHotkeyResponse;
	setHotkey: UnitResponse;
	openOptions: UnitResponse;
	getInstalledOn: GetInstalledOnResponse;
	getReviewed: GetReviewedResponse;
	setReviewed: UnitResponse;
	openReportError: UnitResponse;
	postFormData: PostFormDataResponse;
	getWeirpacks: GetWeirpacksResponse;
	addWeirpack: UnitResponse;
	removeWeirpack: UnitResponse;
};

export type ResponseForRequest<TRequest extends Request> = Extract<
	Response,
	ResponseByRequestKind[TRequest['kind']]
>;
