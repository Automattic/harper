import { type App, Modal, Setting } from 'obsidian';

/** Resolve once on close. Escape, the close button and clicking outside all cancel. */
export class ConfirmModal extends Modal {
	private confirmed = false;

	private constructor(
		app: App,
		private readonly resolve: (confirmed: boolean) => void,
	) {
		super(app);
	}

	static ask(app: App, message: string, action: string): Promise<boolean> {
		return new Promise((resolve) => {
			const modal = new ConfirmModal(app, resolve);
			modal.setTitle('Harper');
			modal.contentEl.createEl('p', { text: message });
			new Setting(modal.contentEl)
				.addButton((button) => button.setButtonText('Cancel').onClick(() => modal.close()))
				.addButton((button) => {
					button
						.setButtonText(action)
						.setWarning()
						.onClick(() => {
							modal.confirmed = true;
							modal.close();
						});
				});
			modal.open();
		});
	}

	onClose() {
		this.resolve(this.confirmed);
	}
}
