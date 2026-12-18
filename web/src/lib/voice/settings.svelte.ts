// Voice preferences, kept in localStorage.

export type InputMode = 'vad' | 'ptt';
export type StreamPreset = '720p30' | '1080p30' | '1080p60';

interface Saved {
	inputDevice: string;
	outputDevice: string;
	inputVolume: number;
	outputVolume: number;
	mode: InputMode;
	/** Voice activity threshold, dBFS (-100 .. 0). */
	threshold: number;
	pttKey: string;
	pttDelay: number;
	noiseSuppression: boolean;
	echoCancellation: boolean;
	autoGain: boolean;
	selfMute: boolean;
	selfDeaf: boolean;
	/** Per-user volume, percent 0..200. */
	userVolume: Record<string, number>;
	localMute: Record<string, boolean>;
	videoDevice: string;
	streamPreset: StreamPreset;
}

const KEY = 'mosh.voice';
const defaults: Saved = {
	inputDevice: 'default',
	outputDevice: 'default',
	inputVolume: 100,
	outputVolume: 100,
	mode: 'vad',
	threshold: -50,
	pttKey: 'Backquote',
	pttDelay: 200,
	noiseSuppression: true,
	echoCancellation: true,
	autoGain: true,
	selfMute: false,
	selfDeaf: false,
	userVolume: {},
	localMute: {},
	videoDevice: 'default',
	streamPreset: '1080p30'
};

function load(): Saved {
	try {
		return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') };
	} catch {
		return { ...defaults };
	}
}

class VoiceSettings {
	s = $state<Saved>(load());

	save() {
		localStorage.setItem(KEY, JSON.stringify(this.s));
	}
	set<K extends keyof Saved>(k: K, v: Saved[K]) {
		this.s[k] = v;
		this.save();
	}
	volumeOf(uid: string) {
		return this.s.userVolume[uid] ?? 100;
	}
	setVolume(uid: string, pct: number) {
		this.s.userVolume[uid] = Math.max(0, Math.min(200, Math.round(pct)));
		this.save();
	}
	isLocallyMuted(uid: string) {
		return !!this.s.localMute[uid];
	}
	toggleLocalMute(uid: string) {
		if (this.s.localMute[uid]) delete this.s.localMute[uid];
		else this.s.localMute[uid] = true;
		this.save();
	}
}

export const voiceSettings = new VoiceSettings();

/** A readable name for a KeyboardEvent.code. */
export function keyLabel(code: string): string {
	if (!code) return 'Not set';
	if (code.startsWith('Key')) return code.slice(3);
	if (code.startsWith('Digit')) return code.slice(5);
	if (code.startsWith('Numpad')) return 'Num ' + code.slice(6);
	if (code.startsWith('Mouse')) return 'Mouse ' + code.slice(5);
	const names: Record<string, string> = {
		Backquote: '`',
		Space: 'Space',
		ControlLeft: 'Left Ctrl',
		ControlRight: 'Right Ctrl',
		ShiftLeft: 'Left Shift',
		ShiftRight: 'Right Shift',
		AltLeft: 'Left Alt',
		AltRight: 'Right Alt',
		CapsLock: 'Caps Lock',
		Tab: 'Tab',
		Minus: '-',
		Equal: '=',
		BracketLeft: '[',
		BracketRight: ']',
		Backslash: '\\',
		Semicolon: ';',
		Quote: "'",
		Comma: ',',
		Period: '.',
		Slash: '/'
	};
	return names[code] ?? code;
}
