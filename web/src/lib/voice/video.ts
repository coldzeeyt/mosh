// Camera / screen share encoding settings and codec choices.
import type { StreamPreset } from './settings.svelte';

export type Layer = 'h' | 'm' | 'l';

/** Three simulcast layers: full, half and quarter resolution. The SFU picks one per viewer. */
export function simulcast(): RTCRtpEncodingParameters[] {
	return [
		{ rid: 'l', scaleResolutionDownBy: 4, active: true },
		{ rid: 'm', scaleResolutionDownBy: 2, active: true },
		{ rid: 'h', scaleResolutionDownBy: 1, active: true }
	];
}

interface LayerSpec {
	maxBitrate: number;
	maxFramerate: number;
}

const CAMERA: Record<Layer, LayerSpec> = {
	l: { maxBitrate: 150_000, maxFramerate: 15 },
	m: { maxBitrate: 500_000, maxFramerate: 30 },
	h: { maxBitrate: 1_500_000, maxFramerate: 30 }
};

export const PRESETS: Record<StreamPreset, { label: string; width: number; height: number; fps: number; bitrate: number }> = {
	'720p30': { label: '720p 30 fps', width: 1280, height: 720, fps: 30, bitrate: 2_500_000 },
	'1080p30': { label: '1080p 30 fps', width: 1920, height: 1080, fps: 30, bitrate: 4_000_000 },
	'1080p60': { label: '1080p 60 fps', width: 1920, height: 1080, fps: 60, bitrate: 6_000_000 }
};

function screenLayers(p: StreamPreset): Record<Layer, LayerSpec> {
	const { fps, bitrate } = PRESETS[p];
	return {
		l: { maxBitrate: 250_000, maxFramerate: Math.min(fps, 15) },
		m: { maxBitrate: Math.round(bitrate / 4), maxFramerate: Math.min(fps, 30) },
		h: { maxBitrate: bitrate, maxFramerate: fps }
	};
}

/** Apply per-layer bitrate and frame rate limits to a simulcast sender. */
export async function tuneSender(sender: RTCRtpSender, kind: 'camera' | 'screen', preset: StreamPreset) {
	const spec = kind === 'camera' ? CAMERA : screenLayers(preset);
	const p = sender.getParameters();
	if (!p.encodings?.length) return;
	for (const e of p.encodings) {
		const s = spec[(e.rid as Layer) ?? 'h'];
		if (!s) continue;
		e.maxBitrate = s.maxBitrate;
		e.maxFramerate = s.maxFramerate;
		e.active = true;
	}
	await sender.setParameters(p).catch((e) => console.warn('setParameters', e));
}

const order = (names: string[]) => (c: RTCRtpCodec) => {
	const i = names.indexOf(c.mimeType.toLowerCase());
	return i < 0 ? names.length : i;
};

/**
 * Codec order for a sender. Screen shares prefer VP9 (then AV1) for crisp text at
 * low bitrate; cameras use VP8, whose simulcast is the most widely supported.
 */
export function preferCodecs(t: RTCRtpTransceiver, kind: 'camera' | 'screen') {
	const caps = RTCRtpReceiver.getCapabilities?.('video');
	if (!caps || !t.setCodecPreferences) return;
	let names = kind === 'screen' ? ['video/vp9', 'video/av1', 'video/vp8', 'video/h264'] : ['video/vp8', 'video/vp9', 'video/h264'];
	const has = (n: string) => caps.codecs.some((c) => c.mimeType.toLowerCase() === n);
	// The answer may list codecs in the server's own order, and the browser sends the
	// first one, so a screen share offers only VP9 / AV1 when it can.
	if (kind === 'screen' && (has('video/vp9') || has('video/av1'))) names = ['video/vp9', 'video/av1'];
	const media = caps.codecs.filter(
		// Profile 0 only: what every decoder handles.
		(c) => names.includes(c.mimeType.toLowerCase()) && !/profile-id=[123]|profile=[12]/.test(c.sdpFmtpLine ?? '')
	);
	const rest = caps.codecs.filter((c) => !names.includes(c.mimeType.toLowerCase()) && /rtx|red|ulpfec|flexfec/i.test(c.mimeType));
	const sorted = [...media].sort((a, b) => order(names)(a) - order(names)(b));
	try {
		t.setCodecPreferences([...sorted, ...rest]);
	} catch (e) {
		console.warn('setCodecPreferences', e);
	}
}

/** Which layer to ask the SFU for, from how large a video is drawn. */
export function layerFor(widthPx: number): Layer {
	const w = widthPx * (globalThis.devicePixelRatio || 1);
	if (w >= 900) return 'h';
	if (w >= 360) return 'm';
	return 'l';
}

/**
 * Edit one m-section of an SDP (found by its a=mid). Used to ask for stereo,
 * high-bitrate Opus on the screen-audio sender only.
 */
export function editSection(sdp: string, mid: string, edit: (section: string) => string): string {
	const parts = sdp.split(/(?=^m=)/m);
	return parts.map((p) => (p.startsWith('m=') && new RegExp(`^a=mid:${mid}\\r?$`, 'm').test(p) ? edit(p) : p)).join('');
}

export function opusFmtp(section: string, params: string): string {
	const m = section.match(/a=rtpmap:(\d+) opus\/48000/i);
	if (!m) return section;
	const re = new RegExp(`a=fmtp:${m[1]} ([^\\r\\n]*)`);
	if (re.test(section)) return section.replace(re, `a=fmtp:${m[1]} ${params}`);
	return section.replace(m[0], `${m[0]}\r\na=fmtp:${m[1]} ${params}`);
}
