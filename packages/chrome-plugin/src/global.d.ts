/// <reference types="svelte" />
/// <reference types="vite/client" />

declare const __APP_VERSION__: string;
declare const __SUGGESTION_FEEDBACK__: {
	starRatingOdds: number;
	suggestionActionsEnabled: boolean;
	includeContext: boolean;
	commit: string;
} | null;
