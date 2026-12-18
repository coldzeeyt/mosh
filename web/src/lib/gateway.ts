// WebSocket gateway connection: identify, heartbeat, auto-reconnect, idle detection.
import { gatewayUrl, getToken } from './api';

type Handler = (op: string, d: any) => void;
export type ConnState = 'connecting' | 'connected' | 'reconnecting' | 'offline';

export class Gateway {
	private ws: WebSocket | null = null;
	private heartbeat: ReturnType<typeof setInterval> | null = null;
	private retry = 0;
	private retryTimer: ReturnType<typeof setTimeout> | null = null;
	private stopped = false;
	private lastAck = 0;
	private afk = false;
	private idleTimer: ReturnType<typeof setTimeout> | null = null;
	/** Round-trip time of the last heartbeat, ms. */
	ping = 0;
	private sentAt = 0;

	constructor(
		private onEvent: Handler,
		private onState: (s: ConnState) => void,
		private onFatal: (code: number) => void
	) {}

	start() {
		this.stopped = false;
		this.connect();
		this.watchActivity();
		addEventListener('online', this.kick);
	}

	stop() {
		this.stopped = true;
		removeEventListener('online', this.kick);
		this.cleanup();
		this.ws?.close(1000);
		this.ws = null;
	}

	private kick = () => {
		if (this.ws?.readyState !== WebSocket.OPEN) {
			this.retry = 0;
			this.scheduleReconnect(0);
		}
	};

	send(op: string, d: unknown) {
		if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ op, d }));
	}

	private connect() {
		const token = getToken();
		if (!token) return;
		this.onState(this.retry === 0 ? 'connecting' : 'reconnecting');
		const ws = new WebSocket(gatewayUrl());
		this.ws = ws;
		ws.onmessage = (e) => {
			let msg: { op: string; d: any };
			try {
				msg = JSON.parse(e.data);
			} catch {
				return;
			}
			switch (msg.op) {
				case 'hello':
					ws.send(JSON.stringify({ op: 'identify', d: { token } }));
					this.startHeartbeat(msg.d.heartbeat_interval);
					break;
				case 'heartbeat_ack':
					this.lastAck = Date.now();
					this.ping = this.lastAck - this.sentAt;
					break;
				case 'ready':
					this.retry = 0;
					this.onState('connected');
					if (this.afk) this.send('presence_update', { afk: true });
					this.onEvent(msg.op, msg.d);
					break;
				default:
					this.onEvent(msg.op, msg.d);
			}
		};
		ws.onclose = (e) => {
			if (this.ws !== ws) return;
			this.cleanup();
			if (this.stopped) return;
			if (e.code === 4001) {
				this.onFatal(e.code);
				return;
			}
			this.onState('reconnecting');
			this.scheduleReconnect();
		};
	}

	private scheduleReconnect(delay?: number) {
		if (this.retryTimer) clearTimeout(this.retryTimer);
		const base = [500, 1000, 2000, 5000, 10000, 20000][Math.min(this.retry, 5)];
		this.retry++;
		const wait = delay ?? base + Math.random() * 500;
		this.retryTimer = setTimeout(() => {
			this.retryTimer = null;
			if (!this.stopped) this.connect();
		}, wait);
	}

	private startHeartbeat(interval: number) {
		this.lastAck = Date.now();
		const beat = () => {
			// No ack for two intervals: the connection is dead even if the socket says otherwise.
			if (Date.now() - this.lastAck > interval * 2 + 5000) {
				this.ws?.close(4000);
				return;
			}
			this.sentAt = Date.now();
			this.send('heartbeat', {});
		};
		this.heartbeat = setInterval(beat, interval);
		setTimeout(beat, 1000);
	}

	private cleanup() {
		if (this.heartbeat) clearInterval(this.heartbeat);
		this.heartbeat = null;
	}

	private watchActivity() {
		const IDLE_MS = 5 * 60 * 1000;
		const active = () => {
			if (this.idleTimer) clearTimeout(this.idleTimer);
			this.idleTimer = setTimeout(() => {
				this.afk = true;
				this.send('presence_update', { afk: true });
			}, IDLE_MS);
			if (this.afk) {
				this.afk = false;
				this.send('presence_update', { afk: false });
			}
		};
		for (const ev of ['pointerdown', 'keydown', 'pointermove', 'focus']) addEventListener(ev, throttle(active, 5000), { passive: true });
		active();
	}
}

function throttle(fn: () => void, ms: number) {
	let last = 0;
	return () => {
		const now = Date.now();
		if (now - last > ms) {
			last = now;
			fn();
		}
	};
}
