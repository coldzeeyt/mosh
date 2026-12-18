// UI sounds. Every file is decoded up front and played through the app's one
// Web Audio context, so a sound starts the moment it's asked for.
import { audioContext, outputNode } from './voice/audio.svelte';

export const SOUND_LIST = [
	{ id: 'message', label: 'Message' },
	{ id: 'mention', label: 'Mention' },
	{ id: 'join', label: 'You join voice' },
	{ id: 'leave', label: 'You leave voice' },
	{ id: 'user_join', label: 'Someone joins your channel' },
	{ id: 'user_leave', label: 'Someone leaves your channel' },
	{ id: 'mute', label: 'Mute' },
	{ id: 'unmute', label: 'Unmute' },
	{ id: 'deafen', label: 'Deafen' },
	{ id: 'undeafen', label: 'Undeafen' },
	{ id: 'ring_in', label: 'Incoming call' },
	{ id: 'ring_out', label: 'Outgoing call' },
	{ id: 'call_end', label: 'Call ended' },
	{ id: 'stream_start', label: 'Stream started' },
	{ id: 'stream_end', label: 'Stream ended' },
	{ id: 'ptt_on', label: 'Push to talk pressed' },
	{ id: 'ptt_off', label: 'Push to talk released' },
	{ id: 'disconnected', label: 'Voice disconnected' }
] as const;

export type SoundId = (typeof SOUND_LIST)[number]['id'];

interface Saved {
	/** Master sound volume, percent 0..100. */
	volume: number;
	/** Sounds turned off. */
	off: Partial<Record<SoundId, boolean>>;
}

const KEY = 'mosh.sounds';
const defaults: Saved = { volume: 70, off: {} };

function load(): Saved {
	try {
		const s = JSON.parse(localStorage.getItem(KEY) ?? '{}');
		return { ...defaults, ...s, off: { ...defaults.off, ...(s.off ?? {}) } };
	} catch {
		return { ...defaults, off: { ...defaults.off } };
	}
}

export interface Loop {
	stop(): void;
}

class Sounds {
	s = $state<Saved>(load());

	private buffers = new Map<SoundId, Promise<AudioBuffer | null>>();
	private bus: GainNode | null = null;
	private lastPlayed = new Map<SoundId, number>();

	private save() {
		localStorage.setItem(KEY, JSON.stringify(this.s));
	}

	enabled(id: SoundId) {
		return !this.s.off[id];
	}

	setEnabled(id: SoundId, on: boolean) {
		if (on) delete this.s.off[id];
		else this.s.off[id] = true;
		this.save();
	}

	setVolume(pct: number) {
		this.s.volume = Math.max(0, Math.min(100, Math.round(pct)));
		this.save();
		if (this.bus) this.bus.gain.setTargetAtTime(this.gainFor(this.s.volume), audioContext().currentTime, 0.02);
	}

	/** The slider feels even across its range when the gain follows its square. */
	private gainFor(pct: number) {
		return (pct / 100) ** 2;
	}

	private output(): GainNode {
		if (!this.bus) {
			const c = audioContext();
			this.bus = c.createGain();
			this.bus.gain.value = this.gainFor(this.s.volume);
			this.bus.connect(outputNode());
		}
		return this.bus;
	}

	private format(): 'ogg' | 'm4a' {
		return new Audio().canPlayType('audio/ogg; codecs="vorbis"') ? 'ogg' : 'm4a';
	}

	private buffer(id: SoundId): Promise<AudioBuffer | null> {
		let p = this.buffers.get(id);
		if (!p) {
			p = fetch(`/sounds/${id}.${this.format()}`)
				.then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(String(r.status)))))
				.then((data) => audioContext().decodeAudioData(data))
				.catch((e) => {
					console.warn('sound', id, e);
					this.buffers.delete(id);
					return null;
				});
			this.buffers.set(id, p);
		}
		return p;
	}

	/** Fetch and decode everything now, so the first play has no delay. */
	preload() {
		for (const { id } of SOUND_LIST) void this.buffer(id);
	}

	/** Play once. `preview` plays even when the sound is switched off (settings page). */
	async play(id: SoundId, preview = false) {
		if (!preview && (!this.enabled(id) || this.s.volume === 0)) return;
		const c = audioContext();
		// Before the page has been clicked the browser keeps audio suspended; a
		// sound queued then would play late and out of context, so drop it.
		if (c.state !== 'running' && !preview) return;
		const now = performance.now();
		if (now - (this.lastPlayed.get(id) ?? 0) < 60) return; // the same event twice
		this.lastPlayed.set(id, now);
		const buf = await this.buffer(id);
		if (!buf) return;
		if (c.state === 'suspended') await c.resume().catch(() => {});
		const src = c.createBufferSource();
		src.buffer = buf;
		src.connect(this.output());
		src.start();
	}

	/** Play on repeat until stopped (ringing). Starts even while audio is suspended, so it's heard once the page is clicked. */
	loop(id: SoundId): Loop {
		let src: AudioBufferSourceNode | null = null;
		let gain: GainNode | null = null;
		let stopped = false;
		if (this.enabled(id)) {
			void this.buffer(id).then((buf) => {
				if (!buf || stopped) return;
				const c = audioContext();
				gain = c.createGain();
				gain.connect(this.output());
				src = c.createBufferSource();
				src.buffer = buf;
				src.loop = true;
				src.connect(gain);
				src.start();
			});
		}
		return {
			stop: () => {
				stopped = true;
				if (!src || !gain) return;
				const c = audioContext();
				gain.gain.setTargetAtTime(0, c.currentTime, 0.015);
				src.stop(c.currentTime + 0.1);
				src = gain = null;
			}
		};
	}
}

export const sounds = new Sounds();
