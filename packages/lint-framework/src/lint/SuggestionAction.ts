export enum SuggestionAction {
	Ignored = 'ignored',
	Applied = 'applied',
	Dismissed = 'dismissed',
}

type PopupAction = Exclude<SuggestionAction, SuggestionAction.Ignored>;

/** Reserve the outcome before an async action starts so a concurrent close cannot report it as ignored. */
export function createSuggestionSession(submit: (action: SuggestionAction) => void) {
	let claimed = false;
	const claimOutcome = () => {
		if (claimed) return false;
		claimed = true;
		return true;
	};

	return {
		close() {
			if (claimOutcome()) submit(SuggestionAction.Ignored);
		},
		run(perform: () => void | boolean | Promise<void> | Promise<boolean>, outcome?: PopupAction) {
			if (!claimOutcome()) return;
			return Promise.resolve()
				.then(perform)
				.then((applied) => {
					if (applied !== false && outcome) submit(outcome);
				});
		},
	};
}
