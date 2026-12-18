// REST client. The API base is the page's own origin unless a server URL was
// chosen (the desktop app connects to a remote server).
const SERVER_KEY = 'mosh.server';
const TOKEN_KEY = 'mosh.token';

export function serverUrl(): string {
	const saved = typeof localStorage !== 'undefined' ? localStorage.getItem(SERVER_KEY) : null;
	if (saved) return saved.replace(/\/$/, '');
	const env = import.meta.env.VITE_API_URL as string | undefined;
	if (env) return env.replace(/\/$/, '');
	return location.origin;
}
export function setServerUrl(url: string | null) {
	if (url) localStorage.setItem(SERVER_KEY, url.replace(/\/$/, ''));
	else localStorage.removeItem(SERVER_KEY);
}
export function gatewayUrl(): string {
	return serverUrl().replace(/^http/, 'ws') + '/gateway';
}
/** Absolute URL for a server-relative path like /files/... */
export function fileUrl(path: string | null | undefined): string | null {
	if (!path) return null;
	if (/^https?:\/\//.test(path)) return path;
	return serverUrl() + path;
}

export function getToken(): string | null {
	return localStorage.getItem(TOKEN_KEY);
}
export function setToken(t: string | null) {
	if (t) localStorage.setItem(TOKEN_KEY, t);
	else localStorage.removeItem(TOKEN_KEY);
}

export class ApiError extends Error {
	constructor(
		public status: number,
		message: string,
		public retryAfter?: number
	) {
		super(message);
	}
}

let onUnauthorized: (() => void) | null = null;
export function setUnauthorizedHandler(fn: () => void) {
	onUnauthorized = fn;
}

export async function api<T = any>(method: string, path: string, body?: unknown): Promise<T> {
	const headers: Record<string, string> = {};
	const token = getToken();
	if (token) headers['Authorization'] = `Bearer ${token}`;
	let payload: BodyInit | undefined;
	if (body instanceof FormData) payload = body;
	else if (body !== undefined) {
		headers['Content-Type'] = 'application/json';
		payload = JSON.stringify(body);
	}
	for (let attempt = 0; ; attempt++) {
		let res: Response;
		try {
			res = await fetch(serverUrl() + '/api' + path, { method, headers, body: payload });
		} catch {
			throw new ApiError(0, "Can't reach the server. Check your connection.");
		}
		if (res.status === 429 && attempt < 2) {
			const data = await res.json().catch(() => ({}));
			await new Promise((r) => setTimeout(r, Math.min(data.retry_after_ms ?? 1000, 5000)));
			continue;
		}
		const data = await res.json().catch(() => ({}));
		if (!res.ok) {
			if (res.status === 401 && token) onUnauthorized?.();
			throw new ApiError(res.status, data.error ?? `Request failed (${res.status})`, data.retry_after_ms);
		}
		return data as T;
	}
}

/** Upload with progress (fetch can't report upload progress). */
export function upload<T = any>(path: string, file: File, onProgress?: (p: number) => void, signal?: AbortSignal): Promise<T> {
	return new Promise((resolve, reject) => {
		const xhr = new XMLHttpRequest();
		xhr.open('POST', serverUrl() + '/api' + path);
		const token = getToken();
		if (token) xhr.setRequestHeader('Authorization', `Bearer ${token}`);
		xhr.upload.onprogress = (e) => e.lengthComputable && onProgress?.(e.loaded / e.total);
		xhr.onload = () => {
			let data: any = {};
			try {
				data = JSON.parse(xhr.responseText);
			} catch {}
			if (xhr.status >= 200 && xhr.status < 300) resolve(data);
			else if (xhr.status === 413) reject(new ApiError(413, 'That file is too large'));
			else reject(new ApiError(xhr.status, data.error ?? 'Upload failed'));
		};
		xhr.onerror = () => reject(new ApiError(0, 'Upload failed. Check your connection.'));
		signal?.addEventListener('abort', () => xhr.abort());
		const fd = new FormData();
		fd.append('file', file, file.name);
		xhr.send(fd);
	});
}
