// Keep the connection open so a pagehide handler can start a transaction
// immediately. A version change must not block another page's upgrade.
const storeName = "slots";

export function openDatabase() {
    return new Promise((resolve, reject) => {
        const request = indexedDB.open("sashiko-save", 1);
        request.onupgradeneeded = () => {
            try {
                request.result.createObjectStore(storeName);
            } catch (error) {
                reject(error);
                request.transaction.abort();
            }
        };
        request.onerror = () => reject(request.error);
        request.onblocked = () => {
            request.onsuccess = () => request.result.close();
            reject(new Error("IndexedDB upgrade blocked"));
        };
        request.onsuccess = () => {
            const db = request.result;
            db.onversionchange = () => db.close();
            resolve(db);
        };
    });
}

// Promise catches synchronous exceptions (including access denial). A put
// request can succeed before the transaction aborts, e.g. on quota failure.
function transact(db, mode, start) {
    return new Promise((resolve, reject) => {
        const tx = db.transaction(storeName, mode);
        tx.onabort = () => reject(tx.error ?? new Error("IndexedDB transaction aborted"));
        const request = start(tx.objectStore(storeName));
        tx.oncomplete = () => resolve(request.result);
    });
}

export async function readRecord(db, key) {
    const rows = await transact(db, "readonly", store => store.getAll(key, 1));
    if (!rows.length) return undefined;
    return typeof rows[0] === "string" ? rows[0] : null;
}

export function replaceRecord(db, key, json) {
    return transact(db, "readwrite", store => store.put(json, key));
}
