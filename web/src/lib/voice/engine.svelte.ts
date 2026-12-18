// Voice connection: gateway voice state + one RTCPeerConnection to the SFU.
import { store } from '../store.svelte';
import { ui } from '../ui.svelte';
import type { Id } from '../types';
import { audioContext, outputNode, dbOf, mic } from './audio.svelte';
import { voiceSettings } from './settings.svelte';

export type VoiceStatus = 'idle' | 'connecting' | 'connected' | 'reconnecting';

interface ServerInfo {
	channel_id: Id;
	endpoint: string;
	token: string;
	ice_servers: RTCIceServer[];
	bitrate: number;
}

interface TrackInfo {
	mid: string;
	user_id: Id;
	source: string;
	kind: 'audio' | 'video';
}

interface Remote {
	mid: string;
	userId: Id;
	source: string;
	kind: 'audio' | 'video';
	track: MediaStreamTrack;
	stream: MediaStream;
	el?: HTMLAudioElement;
	src?: MediaStreamAudioSourceNode;
	analyser?: AnalyserNode;
	gain?: GainNode;
	lastVoiceAt: number;
}

/** Set the Opus parameters the SFU's description asks our encoder to use. */
function tuneOpus(sdp: string, bitrate: number): string {
	const m = sdp.match(/a=rtpmap:(\d+) opus\/48000/i);
	if (!m) return sdp;
	const pt = m[1];
	const want = `minptime=10;useinbandfec=1;stereo=0;sprop-stereo=0;maxaveragebitrate=${bitrate}`;
	const re = new RegExp(`a=fmtp:${pt} ([^\\r\\n]*)`);
	if (re.test(sdp)) return sdp.replace(re, `a=fmtp:${pt} ${want}`);
	return sdp.replace(m[0], `${m[0]}\r\na=fmtp:${pt} ${want}`);
}

class VoiceEngine {
	channelId = $state<Id | null>(null);
	status = $state<VoiceStatus>('idle');
	ping = $state<number | null>(null);
	selfMute = $state(voiceSettings.s.selfMute);
	selfDeaf = $state(voiceSettings.s.selfDeaf);
	/** Remote users currently heard, by user id. */
	speaking = $state<Record<Id, boolean>>({});
	/** Remote media, by mid (video arrives in the next phase). */
	remotes = $state<Record<string, Remote>>({});

	private pc: RTCPeerConnection | null = null;
	private ws: WebSocket | null = null;
	private info: ServerInfo | null = null;
	private tracks: Record<string, TrackInfo> = {};
	private signal: Promise<unknown> = Promise.resolve();
	private attempt = 0;
	private retryTimer: ReturnType<typeof setTimeout> | null = null;
	private statsTimer: ReturnType<typeof setInterval> | null = null;
	private meterTimer: ReturnType<typeof setInterval> | null = null;
	private disconnectTimer: ReturnType<typeof setTimeout> | null = null;
	private buf = new Float32Array(512);
	private started = false;
	private seq = 0;

	start() {
		if (this.started) return;
		this.started = true;
		store.on((op, d) => this.event(op, d));
		addEventListener('keydown', this.keydown, true);
		addEventListener('keyup', this.keyup, true);
		addEventListener('mousedown', this.mousedown, true);
		addEventListener('mouseup', this.mouseup, true);
		addEventListener('blur', () => mic.setPtt(false));
	}

	get connectedChannel() {
		return this.channelId ? store.channels[this.channelId] : undefined;
	}

	isSpeaking(uid: Id): boolean {
		if (uid === store.me?.id) return this.channelId != null && mic.speaking;
		return !!this.speaking[uid];
	}

	// ---------- user actions ----------

	async join(cid: Id) {
		if (!store.voiceEnabled) {
			ui.toast("Voice isn't set up on this Mosh server yet.", true);
			return;
		}
		if (this.channelId === cid && this.status !== 'idle') return;
		audioContext();
		if (this.channelId) this.teardown();
		else void mic.acquire();
		this.channelId = cid;
		this.status = 'connecting';
		this.attempt = 0;
		mic.muted = this.selfMute;
		this.sendState();
	}

	leave() {
		if (!this.channelId) return;
		store.gateway?.send('voice_state_update', { channel_id: null });
		this.drop();
	}

	toggleMute() {
		if (this.selfDeaf) {
			// Unmuting while deafened undeafens too.
			this.selfDeaf = false;
			this.selfMute = false;
		} else {
			this.selfMute = !this.selfMute;
		}
		this.applyFlags();
	}

	toggleDeaf() {
		this.selfDeaf = !this.selfDeaf;
		this.selfMute = this.selfDeaf;
		this.applyFlags();
	}

	private applyFlags() {
		voiceSettings.s.selfMute = this.selfMute;
		voiceSettings.s.selfDeaf = this.selfDeaf;
		voiceSettings.save();
		mic.muted = this.selfMute || this.selfDeaf || (this.serverMuted ?? false);
		this.refreshGains();
		if (this.channelId) this.sendState();
	}

	get serverMuted(): boolean {
		const me = store.me?.id;
		return !!(me && store.voiceStates[me]?.mute);
	}

	/** Volume or local mute changed for someone. */
	refreshGains() {
		const t = audioContext().currentTime;
		for (const r of Object.values(this.remotes)) {
			if (!r.gain) continue;
			const v = this.selfDeaf || voiceSettings.isLocallyMuted(r.userId) ? 0 : voiceSettings.volumeOf(r.userId) / 100;
			r.gain.gain.setTargetAtTime(v, t, 0.02);
		}
	}

	private sendState(reconnect = false) {
		store.gateway?.send('voice_state_update', {
			channel_id: this.channelId,
			self_mute: this.selfMute,
			self_deaf: this.selfDeaf,
			reconnect
		});
	}

	// ---------- gateway events ----------

	private event(op: string, d: any) {
		switch (op) {
			case 'ready':
				// Reclaim our voice session after a gateway reconnect.
				if (this.channelId) this.sendState();
				break;
			case 'voice_server':
				if (d.channel_id !== this.channelId) return;
				this.info = d;
				if (this.status === 'connected' && this.pc?.connectionState === 'connected') return;
				void this.connect();
				break;
			case 'voice_error':
				ui.toast(d.message, true);
				if (this.status === 'connecting') this.drop();
				break;
			case 'voice_state_update': {
				if (d.user_id !== store.me?.id || !this.channelId) return;
				if (!d.channel_id && (!d.session_id || d.session_id === store.sessionId) && this.status !== 'connecting') {
					// A moderator disconnected us, or the channel went away.
					this.drop();
				} else if (d.channel_id && d.session_id !== store.sessionId) {
					// Joined from another device.
					this.drop();
				} else if (d.channel_id) {
					mic.muted = this.selfMute || this.selfDeaf || d.mute;
				}
				break;
			}
		}
	}

	// ---------- media connection ----------

	private async connect() {
		const info = this.info;
		if (!info || !this.channelId) return;
		this.closeMedia();
		this.status = this.attempt > 0 ? 'reconnecting' : 'connecting';
		const seq = ++this.seq;
		// Wait for the microphone so the offer carries a live track.
		await mic.acquire().finally(() => mic.release());
		if (seq !== this.seq || this.info !== info) return;

		const pc = new RTCPeerConnection({ iceServers: info.ice_servers, bundlePolicy: 'max-bundle', rtcpMuxPolicy: 'require' });
		this.pc = pc;
		const tx = pc.addTransceiver(mic.track, { direction: 'sendonly' });
		pc.ontrack = (e) => this.attach(e.transceiver.mid, e.track);
		pc.onconnectionstatechange = () => this.pcState(pc);

		const ws = new WebSocket(info.endpoint);
		this.ws = ws;
		this.tracks = {};
		this.signal = Promise.resolve();
		// Handlers go on before any await, so an early failure is never missed.
		ws.onmessage = (e) => {
			const m = JSON.parse(e.data);
			this.signal = this.signal.then(() => this.signalMessage(pc, ws, m, info)).catch((err) => {
				console.warn('voice signaling', err);
				if (this.pc === pc) this.reconnect();
			});
		};
		ws.onclose = () => {
			if (this.ws === ws) this.reconnect();
		};
		let offered = false;
		const join = () => {
			if (offered && ws.readyState === WebSocket.OPEN)
				ws.send(JSON.stringify({ t: 'join', token: info.token, sdp: pc.localDescription!.sdp, sources: { [tx.mid ?? '0']: 'mic' } }));
		};
		ws.onopen = join;

		const offer = await pc.createOffer();
		await pc.setLocalDescription(offer);
		if (this.pc !== pc) return;
		offered = true;
		join();
	}

	private async signalMessage(pc: RTCPeerConnection, ws: WebSocket, m: any, info: ServerInfo) {
		if (this.pc !== pc) return;
		switch (m.t) {
			case 'answer': {
				await pc.setRemoteDescription({ type: 'answer', sdp: tuneOpus(m.sdp, info.bitrate) });
				const sender = pc.getSenders()[0];
				const p = sender.getParameters();
				if (p.encodings?.[0]) {
					p.encodings[0].maxBitrate = info.bitrate;
					p.encodings[0].priority = 'high';
					p.encodings[0].networkPriority = 'high';
					await sender.setParameters(p).catch(() => {});
				}
				break;
			}
			case 'offer': {
				const before = new Set(Object.keys(this.tracks));
				this.tracks = Object.fromEntries((m.tracks as TrackInfo[]).map((t) => [t.mid, t]));
				for (const mid of before) if (!this.tracks[mid]) this.detach(mid);
				await pc.setRemoteDescription({ type: 'offer', sdp: m.sdp });
				const answer = await pc.createAnswer();
				await pc.setLocalDescription(answer);
				ws.send(JSON.stringify({ t: 'answer', sdp: pc.localDescription!.sdp }));
				// Tracks whose m-line was reused for someone else.
				for (const t of pc.getTransceivers()) {
					if (t.mid && this.tracks[t.mid] && this.remotes[t.mid] && this.remotes[t.mid].userId !== this.tracks[t.mid].user_id) {
						this.detach(t.mid);
						this.attach(t.mid, t.receiver.track);
					}
				}
				break;
			}
			case 'close':
				if (m.reason === 'kicked') this.drop();
				else if (m.reason === 'bad_token') this.reconnect();
				break;
		}
	}

	private pcState(pc: RTCPeerConnection) {
		if (this.pc !== pc) return;
		const s = pc.connectionState;
		if (s === 'connected') {
			if (this.disconnectTimer) clearTimeout(this.disconnectTimer);
			this.disconnectTimer = null;
			this.status = 'connected';
			this.attempt = 0;
			this.startTimers();
		} else if (s === 'failed') {
			this.reconnect();
		} else if (s === 'disconnected') {
			// Often recovers by itself (network blip); give it a moment.
			this.disconnectTimer ??= setTimeout(() => {
				this.disconnectTimer = null;
				if (this.pc === pc && pc.connectionState !== 'connected') this.reconnect();
			}, 4000);
		}
	}

	/** Tear down media and ask for fresh credentials, with backoff. */
	private reconnect() {
		if (!this.channelId || this.retryTimer) return;
		this.closeMedia();
		this.status = 'reconnecting';
		const delay = Math.min(10_000, 500 * 2 ** this.attempt) * (0.75 + Math.random() * 0.5);
		this.attempt++;
		this.retryTimer = setTimeout(() => {
			this.retryTimer = null;
			if (!this.channelId) return;
			if (store.connection !== 'connected') {
				// The gateway will reclaim the session on READY.
				this.reconnect();
				return;
			}
			this.sendState(true);
		}, delay);
	}

	private attach(mid: string | null, track: MediaStreamTrack) {
		if (!mid) return;
		const info = this.tracks[mid];
		if (!info) return;
		this.detach(mid);
		const stream = new MediaStream([track]);
		const r: Remote = { mid, userId: info.user_id, source: info.source, kind: info.kind, track, stream, lastVoiceAt: 0 };
		if (info.kind === 'audio') {
			const c = audioContext();
			// Chrome only feeds remote WebRTC audio into Web Audio while a media element plays it.
			r.el = new Audio();
			r.el.muted = true;
			r.el.srcObject = stream;
			void r.el.play().catch(() => {});
			r.src = c.createMediaStreamSource(stream);
			r.analyser = c.createAnalyser();
			r.analyser.fftSize = 512;
			r.gain = c.createGain();
			r.src.connect(r.analyser);
			r.src.connect(r.gain);
			r.gain.connect(outputNode());
		}
		this.remotes[mid] = r;
		this.refreshGains();
	}

	private detach(mid: string) {
		const r = this.remotes[mid];
		if (!r) return;
		r.src?.disconnect();
		r.gain?.disconnect();
		if (r.el) r.el.srcObject = null;
		delete this.remotes[mid];
		if (r.kind === 'audio' && this.speaking[r.userId]) delete this.speaking[r.userId];
	}

	private startTimers() {
		this.meterTimer ??= setInterval(() => this.meter(), 50);
		this.statsTimer ??= setInterval(() => void this.stats(), 2000);
		void this.stats();
	}

	private meter() {
		const now = performance.now();
		for (const r of Object.values(this.remotes)) {
			if (!r.analyser) continue;
			if (dbOf(r.analyser, this.buf) > -55) r.lastVoiceAt = now;
			const on = now - r.lastVoiceAt < 250 && !voiceSettings.isLocallyMuted(r.userId);
			if (on !== !!this.speaking[r.userId]) {
				if (on) this.speaking[r.userId] = true;
				else delete this.speaking[r.userId];
			}
		}
	}

	private async stats() {
		const pc = this.pc;
		if (!pc) return;
		const report = await pc.getStats();
		let pairId: string | undefined;
		report.forEach((s) => {
			if (s.type === 'transport' && s.selectedCandidatePairId) pairId = s.selectedCandidatePairId;
		});
		report.forEach((s) => {
			const selected = pairId ? s.id === pairId : s.type === 'candidate-pair' && s.nominated && s.state === 'succeeded';
			if (selected && typeof s.currentRoundTripTime === 'number') this.ping = Math.round(s.currentRoundTripTime * 1000);
		});
	}

	private closeMedia() {
		const ws = this.ws;
		this.ws = null;
		ws?.close();
		this.pc?.close();
		this.pc = null;
		for (const mid of Object.keys(this.remotes)) this.detach(mid);
		this.tracks = {};
		if (this.statsTimer) clearInterval(this.statsTimer);
		if (this.meterTimer) clearInterval(this.meterTimer);
		if (this.disconnectTimer) clearTimeout(this.disconnectTimer);
		this.statsTimer = this.meterTimer = this.disconnectTimer = null;
		this.ping = null;
		this.speaking = {};
	}

	/** Forget the voice session locally (left, kicked, or moved elsewhere). */
	private drop() {
		const had = this.channelId != null;
		this.teardown();
		this.channelId = null;
		this.status = 'idle';
		this.info = null;
		if (had) mic.release();
	}

	private teardown() {
		if (this.retryTimer) clearTimeout(this.retryTimer);
		this.retryTimer = null;
		this.closeMedia();
	}

	// ---------- push to talk ----------

	private pttMatches(code: string) {
		return voiceSettings.s.mode === 'ptt' && this.channelId != null && code === voiceSettings.s.pttKey;
	}

	private keydown = (e: KeyboardEvent) => {
		if (!this.pttMatches(e.code) || e.repeat) return;
		const el = e.target as HTMLElement | null;
		const typing = el && (el.isContentEditable || el.tagName === 'INPUT' || el.tagName === 'TEXTAREA');
		if (typing && e.key.length === 1) return;
		mic.setPtt(true);
	};
	private keyup = (e: KeyboardEvent) => {
		if (this.pttMatches(e.code)) mic.setPtt(false);
	};
	private mousedown = (e: MouseEvent) => {
		if (e.button >= 3 && this.pttMatches(`Mouse${e.button + 1}`)) mic.setPtt(true);
	};
	private mouseup = (e: MouseEvent) => {
		if (e.button >= 3 && this.pttMatches(`Mouse${e.button + 1}`)) mic.setPtt(false);
	};

	/** For the desktop app's global hotkey. */
	setPtt(held: boolean) {
		if (voiceSettings.s.mode === 'ptt' && this.channelId) mic.setPtt(held);
	}
}

export const voice = new VoiceEngine();

// Handy for debugging calls from the browser console.
(globalThis as any).__mosh = { voice, mic };
