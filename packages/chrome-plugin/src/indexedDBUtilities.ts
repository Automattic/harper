const storeName = 'uploads';

/** Run one operation on the temporary upload store. Resolve only after commit. */
export async function withUploadStore<T>(
	mode: IDBTransactionMode,
	operation: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
	const db = await new Promise<IDBDatabase>((resolve, reject) => {
		const open = indexedDB.open('harper-weirpack-transfer', 1);
		open.onupgradeneeded = () => open.result.createObjectStore(storeName);
		open.onsuccess = () => resolve(open.result);
		open.onerror = () => reject(open.error);
	});
	try {
		return await new Promise<T>((resolve, reject) => {
			const tx = db.transaction(storeName, mode);
			const request = operation(tx.objectStore(storeName));
			tx.oncomplete = () => resolve(request.result);
			tx.onabort = () => reject(tx.error ?? new Error('Weirpack transfer aborted.'));
		});
	} finally {
		db.close();
	}
}

export function deleteUpload(id: string) {
	return withUploadStore('readwrite', (store) => store.delete(id));
}
