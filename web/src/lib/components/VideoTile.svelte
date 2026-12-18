<script lang="ts">
	import { MicOff, HeadphoneOff, Maximize, Minimize, PictureInPicture2 } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { layerFor } from '#lib/voice/video.js';
	import type { Id, VoiceState } from '#lib/types.js';
	import { memberMenu } from './memberMenu.js';
	import Avatar from './Avatar.svelte';

	let {
		vs,
		source,
		serverId,
		stream,
		focused = false,
		small = false,
		width,
		onfocus
	}: {
		vs: VoiceState;
		source: 'camera' | 'screen';
		serverId: Id | null;
		stream: MediaStream | null;
		focused?: boolean;
		small?: boolean;
		/** Tile width in px, chosen by the grid. */
		width: number;
		onfocus: () => void;
	} = $props();

	let u = $derived(store.users[vs.user_id]);
	let self = $derived(vs.user_id === store.me?.id);
	let speaking = $derived(source === 'camera' && voice.isSpeaking(vs.user_id));
	let name = $derived(u ? store.nameIn(serverId, u) : '');
	let label = $derived(source === 'screen' ? `${name}'s screen` : name);

	let root: HTMLDivElement | undefined = $state();
	let video: HTMLVideoElement | undefined = $state();
	let isFull = $state(false);
	let canPip = typeof document !== 'undefined' && 'pictureInPictureEnabled' in document && document.pictureInPictureEnabled;

	$effect(() => {
		if (!video) return;
		if (video.srcObject !== stream) video.srcObject = stream;
		if (stream) void video.play().catch(() => {});
	});

	// Ask the media server for the simulcast layer that fits how big this is drawn.
	$effect(() => {
		if (self || !stream) return;
		const px = isFull ? screen.width : width;
		voice.requestLayer(vs.user_id, source, layerFor(px));
	});
	$effect(() => {
		const uid = vs.user_id;
		const src = source;
		const me = self;
		// Off screen: drop to the smallest layer.
		return () => !me && voice.requestLayer(uid, src, 'l');
	});

	function toggleFull(e: Event) {
		e.stopPropagation();
		if (document.fullscreenElement) void document.exitFullscreen();
		else if (root?.requestFullscreen) void root.requestFullscreen().catch(() => {});
		else (video as any)?.webkitEnterFullscreen?.();
	}

	async function popOut(e: Event) {
		e.stopPropagation();
		if (!video) return;
		try {
			if (document.pictureInPictureElement === video) await document.exitPictureInPicture();
			else await video.requestPictureInPicture();
		} catch {
			/* not allowed right now */
		}
	}

	function onkey(e: KeyboardEvent) {
		if (e.target === root && (e.key === 'Enter' || e.key === ' ')) {
			e.preventDefault();
			onfocus();
		}
	}
</script>

<svelte:document onfullscreenchange={() => (isFull = document.fullscreenElement === root)} />

{#if u}
	<div
		bind:this={root}
		class="tile"
		class:speaking
		class:focused
		class:small
		class:has-video={!!stream}
		data-user={vs.user_id}
		data-source={source}
		style:width="{width}px"
		role="button"
		tabindex="0"
		aria-label={focused ? `${label}, focused` : label}
		onclick={onfocus}
		onkeydown={onkey}
		oncontextmenu={(e) => memberMenu(e, u, serverId)}
	>
		{#if stream}
			<!-- Sound plays through the voice engine; the element only shows pictures. -->
			<video bind:this={video} class:mirror={self && source === 'camera'} class:contain={source === 'screen'} muted autoplay playsinline></video>
		{:else}
			<Avatar id={u.id} name={u.display_name} src={u.avatar} size={small || width < 200 ? 36 : width < 320 ? 56 : 80} {speaking} />
		{/if}

		<span class="label">
			{#if source === 'screen'}<span class="live-badge">LIVE</span>{/if}
			<span class="lname">{label}</span>
			{#if source === 'camera' && (vs.mute || vs.self_mute)}<MicOff size={14} />{/if}
			{#if source === 'camera' && vs.self_deaf}<HeadphoneOff size={14} />{/if}
		</span>

		{#if stream && !small}
			<span class="tools">
				{#if canPip}
					<button class="tool" title="Pop out" aria-label="Pop out" onclick={popOut}><PictureInPicture2 size={16} /></button>
				{/if}
				<button class="tool" title={isFull ? 'Exit full screen' : 'Full screen'} aria-label={isFull ? 'Exit full screen' : 'Full screen'} onclick={toggleFull}>
					{#if isFull}<Minimize size={16} />{:else}<Maximize size={16} />{/if}
				</button>
			</span>
		{/if}
	</div>
{/if}

<style>
	.tile {
		position: relative;
		aspect-ratio: 16 / 9;
		flex: none;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 1px solid var(--border);
		border-radius: 4px;
		background: var(--bg-2);
		cursor: pointer;
		overflow: hidden;
		--avatar-ring: var(--bg-2);
	}
	.tile:not(.has-video) {
		padding-bottom: 24px;
	}
	.tile.has-video {
		background: #111;
		border-color: #111;
	}
	.tile:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}
	.tile.speaking {
		border-color: var(--speaking);
		box-shadow: inset 0 0 0 2px var(--speaking);
	}
	.tile:fullscreen {
		border: 0;
		border-radius: 0;
		cursor: default;
	}
	video {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	video.contain,
	.tile.focused video,
	.tile:fullscreen video {
		object-fit: contain;
	}
	video.mirror {
		transform: scaleX(-1);
	}
	.label {
		position: absolute;
		left: 6px;
		bottom: 6px;
		max-width: calc(100% - 12px);
		display: flex;
		align-items: center;
		gap: 5px;
		padding: 2px 7px;
		border-radius: 3px;
		background: rgb(0 0 0 / 0.6);
		color: #fff;
		font-size: 14px;
		font-weight: 600;
		white-space: nowrap;
	}
	.tile:not(.has-video) .label {
		background: none;
		color: var(--text);
		left: 0;
		right: 0;
		max-width: none;
		justify-content: center;
	}
	.lname {
		overflow: hidden;
		text-overflow: ellipsis;
		min-width: 0;
	}
	.small .label {
		font-size: 13px;
		bottom: 3px;
		left: 3px;
		padding: 1px 5px;
	}
	.tools {
		position: absolute;
		top: 6px;
		right: 6px;
		display: flex;
		gap: 4px;
		opacity: 0;
		transition: opacity 0.12s;
	}
	.tile:hover .tools,
	.tile:focus-within .tools,
	.tile.focused .tools {
		opacity: 1;
	}
	@media (hover: none) {
		.tools {
			opacity: 1;
		}
	}
	.tool {
		width: 30px;
		height: 30px;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 0;
		border-radius: 3px;
		background: rgb(0 0 0 / 0.6);
		color: #fff;
		cursor: pointer;
	}
	.tool:hover {
		background: rgb(0 0 0 / 0.8);
	}
</style>
