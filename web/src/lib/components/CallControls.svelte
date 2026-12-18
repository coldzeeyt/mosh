<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Mic, MicOff, Headphones, HeadphoneOff, PhoneOff, Video, VideoOff, ScreenShare, ScreenShareOff } from '@lucide/svelte';
	import { ui } from '#lib/ui.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { voiceSettings, type StreamPreset } from '#lib/voice/settings.svelte.js';
	import { PRESETS } from '#lib/voice/video.js';

	let { size = 20, hangLabel = 'Disconnect', extra }: { size?: number; hangLabel?: string; extra?: Snippet } = $props();

	// Phones and tablets can't share their screen from a browser.
	const canShare = typeof navigator !== 'undefined' && !!navigator.mediaDevices?.getDisplayMedia;

	function goLive(e: MouseEvent) {
		if (voice.streamOn) return voice.stopStream();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		ui.openMenu(
			{ clientX: r.left, clientY: r.top - 4 },
			(Object.keys(PRESETS) as StreamPreset[]).map((p) => ({
				label: PRESETS[p].label,
				checked: voiceSettings.s.streamPreset === p,
				action: () => void voice.startStream(p)
			}))
		);
	}
</script>

<div class="cc" style:--btn="{size + 26}px">
	<button class="round" class:off={voice.selfMute} aria-pressed={voice.selfMute} title={voice.selfMute ? 'Unmute' : 'Mute'} aria-label={voice.selfMute ? 'Unmute' : 'Mute'} onclick={() => voice.toggleMute()}>
		{#if voice.selfMute}<MicOff {size} />{:else}<Mic {size} />{/if}
	</button>
	<button class="round" class:off={voice.selfDeaf} aria-pressed={voice.selfDeaf} title={voice.selfDeaf ? 'Undeafen' : 'Deafen'} aria-label={voice.selfDeaf ? 'Undeafen' : 'Deafen'} onclick={() => voice.toggleDeaf()}>
		{#if voice.selfDeaf}<HeadphoneOff {size} />{:else}<Headphones {size} />{/if}
	</button>
	{#if voice.canVideo}
		<button class="round" class:on={voice.videoOn} aria-pressed={voice.videoOn} title={voice.videoOn ? 'Turn off camera' : 'Turn on camera'} aria-label={voice.videoOn ? 'Turn off camera' : 'Turn on camera'} onclick={() => voice.toggleVideo()}>
			{#if voice.videoOn}<Video {size} />{:else}<VideoOff {size} />{/if}
		</button>
		{#if canShare}
			<button class="round" class:on={voice.streamOn} aria-pressed={voice.streamOn} title={voice.streamOn ? 'Stop streaming' : 'Share your screen'} aria-label={voice.streamOn ? 'Stop streaming' : 'Share your screen'} onclick={goLive}>
				{#if voice.streamOn}<ScreenShareOff {size} />{:else}<ScreenShare {size} />{/if}
			</button>
		{/if}
	{/if}
	{@render extra?.()}
	<button class="round hang" title={hangLabel} aria-label={hangLabel} onclick={() => voice.leave()}><PhoneOff {size} /></button>
</div>

<style>
	.cc {
		display: flex;
		align-items: center;
		justify-content: center;
		flex-wrap: wrap;
		gap: 10px;
	}
	.cc :global(.round) {
		width: var(--btn);
		height: var(--btn);
		flex: none;
		border-radius: 50%;
		border: 1px solid var(--border-strong);
		background: var(--bg-2);
		color: var(--text);
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
	}
	.cc :global(.round:hover) {
		background: var(--bg-hover);
	}
	.cc :global(.round.off) {
		color: var(--danger);
	}
	.cc :global(.round.on) {
		background: var(--text);
		border-color: var(--text);
		color: var(--bg);
	}
	.cc :global(.round.hang) {
		background: var(--danger);
		border-color: var(--danger);
		color: #fff;
	}
</style>
