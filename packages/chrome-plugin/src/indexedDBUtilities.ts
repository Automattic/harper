/** Access temporary uploads or installed archives. Resolve only after the transaction commits. */
export async function withWeirpackStore<T>(
	storeName: 'uploads' | 'installed',
	mode: IDBTransactionMode,
	operation: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
	const db = await new Promise<IDBDatabase>((resolve, reject) => {
		const open = indexedDB.open('harper-weirpack-transfer', 2);
		open.onupgradeneeded = ({ oldVersion }) => {
			if (oldVersion < 1) open.result.createObjectStore('uploads');
			open.result.createObjectStore('installed');
		};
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

export function withUploadStore<T>(
	mode: IDBTransactionMode,
	operation: (store: IDBObjectStore) => IDBRequest<T>,
) {
	return withWeirpackStore('uploads', mode, operation);
}

export function deleteUpload(id: string) {
	return withUploadStore('readwrite', (store) => store.delete(id));
}
