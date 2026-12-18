// Voice and video connection: gateway voice state + one RTCPeerConnection to the SFU.
import { store } from '../store.svelte';
import { sounds } from '../sounds.svelte';
import { ui } from '../ui.svelte';
import { KIND, type Id } from '../types';
import { audioContext, outputNode, dbOf, mic } from './audio.svelte';
import { voiceSettings, type StreamPreset } from './settings.svelte';
import { simulcast, tuneSender, preferCodecs, PRESETS, editSection, opusFmtp, type Layer } from './video';

export type VoiceStatus = 'idle' | 'connecting' | 'connected' | 'reconnecting';

interface ServerInfo {
	channel_id: Id;
	endpoint: string;
	token: string;
	ice_servers: RTCIceServer[];
	bitrate: number;
	/** May send camera / screen share. */
	video: boolean;
}

interface TrackInfo {
	mid: string;
	user_id: Id;
	source: string;
	kind: 'audio' | 'video';
}

export interface Remote {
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
	/** Remote media, by mid. */
	remotes = $state<Record<string, Remote>>({});
	videoOn = $state(false);
	streamOn = $state(false);
	/** Our own camera and screen, for self view. */
	localCamera = $state<MediaStream | null>(null);
	localScreen = $state<MediaStream | null>(null);

	private pc: RTCPeerConnection | null = null;
	private ws: WebSocket | null = null;
	private info = $state.raw<ServerInfo | null>(null);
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
	private txMic: RTCRtpTransceiver | null = null;
	private txCam: RTCRtpTransceiver | null = null;
	private txScreen: RTCRtpTransceiver | null = null;
	private txScreenAudio: RTCRtpTransceiver | null = null;
	/** Simulcast layer wanted per remote video ("user:source"). */
	private layers = new Map<string, Layer>();

	start() {
		if (this.started) return;
		this.started = true;
		store.on((op, d) => this.event(op, d));
		addEventListener('keydown', this.keydown, true);
		addEventListener('keyup', this.keyup, true);
		addEventListener('mousedown', this.mousedown, true);
		addEventListener('mouseup', this.mouseup, true);
		addEventListener('blur', () => this.ptt(false));
	}

	get connectedChannel() {
		return this.channelId ? store.channels[this.channelId] : undefined;
	}

	/** Whether this call lets us send camera / screen share. */
	get canVideo(): boolean {
		return !!this.info?.video;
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
		const kind = this.connectedChannel?.kind;
		void sounds.play(kind === KIND.DM || kind === KIND.GROUP_DM ? 'call_end' : 'leave');
		store.gateway?.send('voice_state_update', { channel_id: null });
		this.drop();
	}

	toggleMute() {
		if (this.selfDeaf) {
			// Unmuting while deafened undeafens too.
			this.selfDeaf = false;
			this.selfMute = false;
			void sounds.play('undeafen');
		} else {
			this.selfMute = !this.selfMute;
			void sounds.play(this.selfMute ? 'mute' : 'unmute');
		}
		this.applyFlags();
	}

	toggleDeaf() {
		this.selfDeaf = !this.selfDeaf;
		this.selfMute = this.selfDeaf;
		void sounds.play(this.selfDeaf ? 'deafen' : 'undeafen');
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

	// ---------- camera and screen share ----------

	async toggleVideo() {
		if (this.videoOn) return this.stopVideo();
		if (!this.channelId || !this.canVideo) return;
		try {
			const dev = voiceSettings.s.videoDevice;
			const s = await navigator.mediaDevices.getUserMedia({
				video: {
					deviceId: dev && dev !== 'default' ? { exact: dev } : undefined,
					width: { ideal: 1280 },
					height: { ideal: 720 },
					frameRate: { ideal: 30, max: 30 }
				}
			});
			const track = s.getVideoTracks()[0];
			if (!this.channelId) return track.stop();
			track.contentHint = 'motion';
			track.onended = () => this.localCamera?.getVideoTracks()[0] === track && this.stopVideo();
			this.localCamera = new MediaStream([track]);
			this.videoOn = true;
			await this.txCam?.sender.replaceTrack(track);
			if (this.txCam) await tuneSender(this.txCam.sender, 'camera', voiceSettings.s.streamPreset);
			this.sendState();
		} catch (e) {
			ui.toast(e instanceof DOMException && e.name === 'NotAllowedError' ? 'Camera access was blocked.' : "Couldn't start the camera.", true);
		}
	}

	stopVideo(announce = true) {
		this.localCamera?.getTracks().forEach((t) => t.stop());
		this.localCamera = null;
		const was = this.videoOn;
		this.videoOn = false;
		void this.txCam?.sender.replaceTrack(null).catch(() => {});
		if (was && announce && this.channelId) this.sendState();
	}

	/** Switch camera without turning it off. */
	async restartVideo() {
		if (!this.videoOn) return;
		this.stopVideo(false);
		await this.toggleVideo();
	}

	async startStream(preset: StreamPreset = voiceSettings.s.streamPreset) {
		if (!this.channelId || !this.canVideo) return;
		voiceSettings.set('streamPreset', preset);
		const p = PRESETS[preset];
		let s: MediaStream;
		try {
			s = await navigator.mediaDevices.getDisplayMedia({
				video: { width: { ideal: p.width }, height: { ideal: p.height }, frameRate: { ideal: p.fps, max: p.fps } },
				// System / tab audio where the browser offers it (Chrome on Windows, tab audio elsewhere).
				audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
				// Non-standard hints Chrome understands.
				...({ systemAudio: 'include', selfBrowserSurface: 'exclude', surfaceSwitching: 'include' } as object)
			});
		} catch (e) {
			if (!(e instanceof DOMException && e.name === 'NotAllowedError')) ui.toast("Couldn't start screen sharing.", true);
			return;
		}
		if (!this.channelId) return s.getTracks().forEach((t) => t.stop());
		this.stopStream(false);
		const video = s.getVideoTracks()[0];
		video.contentHint = p.fps >= 60 ? 'motion' : 'detail';
		// The browser's own "Stop sharing" button.
		video.onended = () => this.localScreen === s && this.stopStream();
		this.localScreen = s;
		this.streamOn = true;
		await this.txScreen?.sender.replaceTrack(video);
		if (this.txScreen) await tuneSender(this.txScreen.sender, 'screen', preset);
		await this.txScreenAudio?.sender.replaceTrack(s.getAudioTracks()[0] ?? null);
		void sounds.play('stream_start');
		this.sendState();
	}

	stopStream(announce = true) {
		this.localScreen?.getTracks().forEach((t) => t.stop());
		this.localScreen = null;
		const was = this.streamOn;
		this.streamOn = false;
		void this.txScreen?.sender.replaceTrack(null).catch(() => {});
		void this.txScreenAudio?.sender.replaceTrack(null).catch(() => {});
		if (was && announce && this.channelId) {
			void sounds.play('stream_end');
			this.sendState();
		}
	}

	/** Ask the SFU for the layer that suits how large `userId`'s video is drawn. */
	requestLayer(userId: Id, source: string, layer: Layer) {
		const key = `${userId}:${source}`;
		if (this.layers.get(key) === layer) return;
		this.layers.set(key, layer);
		this.sendLayer(userId, source, layer);
	}

	private sendLayer(userId: Id, source: string, layer: Layer) {
		if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ t: 'layer', user_id: userId, source, layer }));
	}

	/** Remote video tracks of one user, by source. */
	videoOf(userId: Id, source: 'camera' | 'screen'): Remote | undefined {
		return Object.values(this.remotes).find((r) => r.kind === 'video' && r.userId === userId && r.source === source);
	}

	private sendState(reconnect = false) {
		store.gateway?.send('voice_state_update', {
			channel_id: this.channelId,
			self_mute: this.selfMute,
			self_deaf: this.selfDeaf,
			self_video: this.videoOn,
			self_stream: this.streamOn,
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
					if (this.videoOn && !d.self_video) this.stopVideo(false);
					if (this.streamOn && !d.self_stream) this.stopStream(false);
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
		// Every sender we may ever use is in the first offer, so turning the camera
		// or screen share on later is a track swap with no renegotiation.
		const tx = pc.addTransceiver(mic.track, { direction: 'sendonly' });
		this.txMic = tx;
		this.txCam = this.txScreen = this.txScreenAudio = null;
		if (info.video) {
			const cam = this.localCamera?.getVideoTracks()[0];
			const scr = this.localScreen?.getVideoTracks()[0];
			const scrAudio = this.localScreen?.getAudioTracks()[0];
			this.txCam = pc.addTransceiver(cam ?? 'video', { direction: 'sendonly', sendEncodings: simulcast() });
			this.txScreen = pc.addTransceiver(scr ?? 'video', { direction: 'sendonly', sendEncodings: simulcast() });
			this.txScreenAudio = pc.addTransceiver(scrAudio ?? 'audio', { direction: 'sendonly' });
			preferCodecs(this.txCam, 'camera');
			preferCodecs(this.txScreen, 'screen');
		}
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
				ws.send(JSON.stringify({ t: 'join', token: info.token, sdp: pc.localDescription!.sdp, sources: this.sources() }));
		};
		ws.onopen = join;

		const offer = await pc.createOffer();
		await pc.setLocalDescription(offer);
		if (this.pc !== pc) return;
		offered = true;
		join();
	}

	/** Which of our m-lines carries what, for the SFU. */
	private sources(): Record<string, string> {
		const out: Record<string, string> = {};
		const add = (t: RTCRtpTransceiver | null, name: string) => t?.mid != null && (out[t.mid] = name);
		add(this.txMic, 'mic');
		add(this.txCam, 'camera');
		add(this.txScreen, 'screen');
		add(this.txScreenAudio, 'screen_audio');
		return out;
	}

	private async signalMessage(pc: RTCPeerConnection, ws: WebSocket, m: any, info: ServerInfo) {
		if (this.pc !== pc) return;
		switch (m.t) {
			case 'answer': {
				let sdp = tuneOpus(m.sdp, info.bitrate);
				// Game and music audio from a screen share: stereo, high bitrate.
				const sam = this.txScreenAudio?.mid;
				if (sam) sdp = editSection(sdp, sam, (sec) => opusFmtp(sec, 'minptime=10;useinbandfec=1;stereo=1;sprop-stereo=1;maxaveragebitrate=128000'));
				await pc.setRemoteDescription({ type: 'answer', sdp });
				const sender = this.txMic?.sender ?? pc.getSenders()[0];
				const p = sender.getParameters();
				if (p.encodings?.[0]) {
					p.encodings[0].maxBitrate = info.bitrate;
					p.encodings[0].priority = 'high';
					p.encodings[0].networkPriority = 'high';
					await sender.setParameters(p).catch(() => {});
				}
				if (this.txCam) await tuneSender(this.txCam.sender, 'camera', voiceSettings.s.streamPreset);
				if (this.txScreen) await tuneSender(this.txScreen.sender, 'screen', voiceSettings.s.streamPreset);
				// Layers chosen before a reconnect still apply.
				for (const [key, layer] of this.layers) {
					const [uid, source] = key.split(':');
					this.sendLayer(uid, source, layer);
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
			if (this.status === 'connecting') void sounds.play('join');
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
		if (this.status === 'connected') void sounds.play('disconnected');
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
		if (info.kind === 'video') {
			const want = this.layers.get(`${info.user_id}:${info.source}`);
			if (want) this.sendLayer(info.user_id, info.source, want);
		}
	}

	private detach(mid: string) {
		const r = this.remotes[mid];
		if (!r) return;
		r.src?.disconnect();
		r.gain?.disconnect();
		if (r.el) r.el.srcObject = null;
		delete this.remotes[mid];
		if (r.source === 'mic' && this.speaking[r.userId]) delete this.speaking[r.userId];
	}

	private startTimers() {
		this.meterTimer ??= setInterval(() => this.meter(), 50);
		this.statsTimer ??= setInterval(() => void this.stats(), 2000);
		void this.stats();
	}

	private meter() {
		const now = performance.now();
		for (const r of Object.values(this.remotes)) {
			// Speaking rings follow the microphone only, not shared screen audio.
			if (!r.analyser || r.source !== 'mic') continue;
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
		this.stopVideo(false);
		this.stopStream(false);
		this.layers.clear();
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
		this.ptt(true);
	};
	private keyup = (e: KeyboardEvent) => {
		if (this.pttMatches(e.code)) this.ptt(false);
	};
	private mousedown = (e: MouseEvent) => {
		if (e.button >= 3 && this.pttMatches(`Mouse${e.button + 1}`)) this.ptt(true);
	};
	private mouseup = (e: MouseEvent) => {
		if (e.button >= 3 && this.pttMatches(`Mouse${e.button + 1}`)) this.ptt(false);
	};

	private ptt(held: boolean) {
		if (held === mic.pttHeld) return;
		// No click while muted: nothing is being sent either way.
		if (!this.selfMute && !this.selfDeaf) void sounds.play(held ? 'ptt_on' : 'ptt_off');
		mic.setPtt(held);
	}

	/** For the desktop app's global hotkey. */
	setPtt(held: boolean) {
		if (voiceSettings.s.mode === 'ptt' && this.channelId) this.ptt(held);
	}
}

export const voice = new VoiceEngine();

// Handy for debugging calls from the browser console.
(globalThis as any).__mosh = { voice, mic };
