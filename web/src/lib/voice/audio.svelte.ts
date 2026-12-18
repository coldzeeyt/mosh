// One Web Audio context for the whole app: microphone processing, remote
// voices and (later) UI sounds all go through it.
import { RnnoiseWorkletNode, loadRnnoise } from '@sapphi-red/web-noise-suppressor';
import rnnoiseWorkletUrl from '@sapphi-red/web-noise-suppressor/rnnoiseWorklet.js?url';
import rnnoiseWasmUrl from '@sapphi-red/web-noise-suppressor/rnnoise.wasm?url';
import rnnoiseSimdUrl from '@sapphi-red/web-noise-suppressor/rnnoise_simd.wasm?url';
import { voiceSettings } from './settings.svelte';

let ctx: AudioContext | null = null;
let master: GainNode | null = null;
let sinkEl: HTMLAudioElement | null = null;

export function audioContext(): AudioContext {
	if (!ctx) {
		ctx = new AudioContext({ latencyHint: 'interactive', sampleRate: 48000 });
		master = ctx.createGain();
		master.gain.value = voiceSettings.s.outputVolume / 100;
		master.connect(ctx.destination);
		void applyOutputDevice();
		// Browsers start contexts suspended until the page is interacted with.
		const resume = () => ctx?.state === 'suspended' && ctx.resume();
		addEventListener('pointerdown', resume, { capture: true });
		addEventListener('keydown', resume, { capture: true });
	}
	return ctx;
}

/** Everything audible ends here (remote voices, mic test, sounds). */
export function outputNode(): GainNode {
	audioContext();
	return master!;
}

export function setOutputVolume(pct: number) {
	if (master) master.gain.setTargetAtTime(pct / 100, ctx!.currentTime, 0.02);
}

/** Route output to the chosen device. Uses AudioContext.setSinkId where available, else an audio element. */
export async function applyOutputDevice() {
	if (!ctx || !master) return;
	const id = voiceSettings.s.outputDevice;
	const c = ctx as AudioContext & { setSinkId?: (id: string) => Promise<void> };
	if (typeof c.setSinkId === 'function') {
		try {
			await c.setSinkId(id === 'default' ? '' : id);
		} catch (e) {
			console.warn('setSinkId', e);
		}
		return;
	}
	if (id === 'default') {
		if (sinkEl) {
			master.disconnect();
			master.connect(ctx.destination);
			sinkEl.pause();
			sinkEl = null;
		}
		return;
	}
	const el = sinkEl ?? new Audio();
	if (!sinkEl) {
		const dest = ctx.createMediaStreamDestination();
		master.disconnect();
		master.connect(dest);
		el.srcObject = dest.stream;
		sinkEl = el;
	}
	const a = el as HTMLAudioElement & { setSinkId?: (id: string) => Promise<void> };
	try {
		await a.setSinkId?.(id);
	} catch (e) {
		console.warn('setSinkId', e);
	}
	void el.play().catch(() => {});
}

let rnnoiseWasm: Promise<ArrayBuffer> | null = null;
let workletLoaded: Promise<void> | null = null;

async function rnnoiseNode(c: AudioContext): Promise<AudioWorkletNode | null> {
	try {
		rnnoiseWasm ??= loadRnnoise({ url: rnnoiseWasmUrl, simdUrl: rnnoiseSimdUrl });
		workletLoaded ??= c.audioWorklet.addModule(rnnoiseWorkletUrl);
		const [wasm] = await Promise.all([rnnoiseWasm, workletLoaded]);
		return new RnnoiseWorkletNode(c, { maxChannels: 1, wasmBinary: wasm });
	} catch (e) {
		console.warn('RNNoise unavailable', e);
		return null;
	}
}

export function dbOf(analyser: AnalyserNode, buf: Float32Array<ArrayBuffer>): number {
	analyser.getFloatTimeDomainData(buf);
	let sum = 0;
	for (let i = 0; i < buf.length; i++) sum += buf[i] * buf[i];
	const rms = Math.sqrt(sum / buf.length);
	return rms > 0 ? Math.max(-100, 20 * Math.log10(rms)) : -100;
}

/**
 * Microphone → (RNNoise) → input volume → analyser → gate → one constant track.
 * The sent track never changes, so switching devices or processing needs no renegotiation.
 */
export class Mic {
	/** Current input level, dBFS. */
	level = $state(-100);
	/** Gate open and not muted: we are being heard. */
	speaking = $state(false);
	error = $state<string | null>(null);
	running = $state(false);
	muted = false;
	pttHeld = false;
	private pttReleasedAt = 0;
	private lastVoiceAt = 0;
	private gateOpen = false;

	private stream: MediaStream | null = null;
	private source: MediaStreamAudioSourceNode | null = null;
	private denoise: AudioWorkletNode | null = null;
	private input!: GainNode;
	private analyser!: AnalyserNode;
	private gate!: GainNode;
	private monitor: GainNode | null = null;
	private dest!: MediaStreamAudioDestinationNode;
	private timer: ReturnType<typeof setInterval> | null = null;
	private buf = new Float32Array(1024);
	private users = 0;
	private starting: Promise<void> | null = null;

	/** The track to send. Silent until start() succeeds. */
	get track(): MediaStreamTrack {
		this.build();
		return this.dest.stream.getAudioTracks()[0];
	}

	private build() {
		if (this.dest) return;
		const c = audioContext();
		this.input = c.createGain();
		this.analyser = c.createAnalyser();
		this.analyser.fftSize = 1024;
		this.gate = c.createGain();
		this.gate.gain.value = 0;
		this.dest = c.createMediaStreamDestination();
		this.input.connect(this.analyser);
		this.analyser.connect(this.gate);
		this.gate.connect(this.dest);
	}

	/** Start capturing; reference counted (voice + settings page may both use it). */
	async acquire() {
		this.users++;
		if (!this.running) await (this.starting ??= this.open().finally(() => (this.starting = null)));
	}

	release() {
		this.users = Math.max(0, this.users - 1);
		if (this.users === 0) this.close();
	}

	private async open(): Promise<void> {
		this.build();
		const s = voiceSettings.s;
		try {
			const stream = await navigator.mediaDevices.getUserMedia({
				audio: {
					deviceId: s.inputDevice && s.inputDevice !== 'default' ? { exact: s.inputDevice } : undefined,
					echoCancellation: s.echoCancellation,
					autoGainControl: s.autoGain,
					// RNNoise does a better job than the browser's suppressor; don't run both.
					noiseSuppression: !s.noiseSuppression,
					channelCount: 1,
					sampleRate: 48000
				}
			});
			this.error = null;
			await this.wire(stream);
		} catch (e) {
			const err = e as DOMException;
			this.error =
				err.name === 'NotAllowedError'
					? 'Microphone access is blocked. Allow it in your browser to talk.'
					: err.name === 'NotFoundError' || err.name === 'OverconstrainedError'
						? 'No microphone found.'
						: 'Could not open the microphone.';
			if (err.name === 'OverconstrainedError' && s.inputDevice !== 'default') {
				voiceSettings.set('inputDevice', 'default');
				return this.open();
			}
		}
	}

	private async wire(stream: MediaStream) {
		const c = audioContext();
		this.unwire();
		this.stream = stream;
		this.source = c.createMediaStreamSource(stream);
		this.denoise = voiceSettings.s.noiseSuppression ? await rnnoiseNode(c) : null;
		if (this.stream !== stream) return; // replaced while loading
		if (this.denoise) {
			this.source.connect(this.denoise);
			this.denoise.connect(this.input);
		} else {
			this.source.connect(this.input);
		}
		this.input.gain.value = voiceSettings.s.inputVolume / 100;
		this.running = true;
		this.timer ??= setInterval(() => this.tick(), 20);
		stream.getAudioTracks()[0]?.addEventListener('ended', () => {
			if (this.stream === stream) void this.restart();
		});
	}

	private unwire() {
		this.source?.disconnect();
		this.denoise?.disconnect();
		(this.denoise as RnnoiseWorkletNode | null)?.destroy?.();
		this.denoise = null;
		this.source = null;
		this.stream?.getTracks().forEach((t) => t.stop());
		this.stream = null;
	}

	private close() {
		this.unwire();
		if (this.timer) clearInterval(this.timer);
		this.timer = null;
		this.running = false;
		this.level = -100;
		this.speaking = false;
		if (this.gate) this.gate.gain.value = 0;
		this.gateOpen = false;
	}

	/** Reopen with the current settings (device or processing changed). */
	async restart() {
		if (this.users === 0) return;
		this.running = false;
		await this.open();
	}

	setInputVolume(pct: number) {
		if (this.input) this.input.gain.setTargetAtTime(pct / 100, audioContext().currentTime, 0.02);
	}

	setPtt(held: boolean) {
		if (this.pttHeld && !held) this.pttReleasedAt = performance.now();
		this.pttHeld = held;
		this.tick();
	}

	/** Hear yourself (settings mic test). */
	setMonitor(on: boolean) {
		this.build();
		if (on && !this.monitor) {
			this.monitor = audioContext().createGain();
			this.gate.connect(this.monitor);
			this.monitor.connect(outputNode());
		} else if (!on && this.monitor) {
			this.monitor.disconnect();
			this.gate.disconnect(this.monitor);
			this.monitor = null;
		}
	}

	private tick() {
		if (!this.running) return;
		const now = performance.now();
		const db = dbOf(this.analyser, this.buf);
		this.level = db;
		const s = voiceSettings.s;
		let open: boolean;
		if (s.mode === 'ptt') {
			open = this.pttHeld || now - this.pttReleasedAt < s.pttDelay;
		} else {
			if (db > s.threshold) this.lastVoiceAt = now;
			// Short hangover so word endings aren't clipped.
			open = now - this.lastVoiceAt < 300;
		}
		const live = open && !this.muted;
		if (live !== this.gateOpen) {
			this.gateOpen = live;
			const g = this.gate.gain;
			const t = audioContext().currentTime;
			g.cancelScheduledValues(t);
			g.setTargetAtTime(live ? 1 : 0, t, live ? 0.003 : 0.03);
		}
		const speaking = live && (s.mode === 'vad' || db > -65);
		if (speaking !== this.speaking) this.speaking = speaking;
	}
}

export const mic = new Mic();
