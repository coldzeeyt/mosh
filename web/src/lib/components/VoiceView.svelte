<script lang="ts">
	import { Menu, Volume2, Phone } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { mic } from '#lib/voice/audio.svelte.js';
	import type { Channel } from '#lib/types.js';
	import VideoGrid from './VideoGrid.svelte';
	import CallControls from './CallControls.svelte';

	let { channel }: { channel: Channel } = $props();
	let people = $derived(store.voiceIn(channel.id));
	let joined = $derived(voice.channelId === channel.id);
	let full = $derived(channel.user_limit > 0 && people.length >= channel.user_limit && !joined);
</script>

<section class="vv">
	<header class="top">
		<button class="icon-btn mobile" aria-label="Open channels" onclick={() => (ui.leftOpen = true)}><Menu size={20} /></button>
		<Volume2 size={20} class="hash" />
		<h1 class="title">{channel.name}</h1>
		<span class="spacer"></span>
		{#if channel.user_limit > 0}<span class="meta">{people.length} / {channel.user_limit}</span>{/if}
	</header>

	<div class="stage">
		{#if people.length}
			<VideoGrid {people} serverId={channel.server_id} />
		{:else}
			<div class="empty">
				<h2>{channel.name}</h2>
				<p>Nobody is here yet.</p>
			</div>
		{/if}
	</div>

	<footer class="controls">
		{#if joined}
			{#if mic.error}<p class="warn">{mic.error}</p>{/if}
			<CallControls />
		{:else}
			<button class="btn primary" disabled={full} onclick={() => voice.join(channel.id)}><Phone size={17} /> {full ? 'Channel is full' : 'Join voice'}</button>
		{/if}
	</footer>
</section>

<style>
	.vv {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		background: var(--bg);
	}
	.top {
		display: flex;
		align-items: center;
		gap: 8px;
		height: 48px;
		padding: 0 10px 0 16px;
		border-bottom: 1px solid var(--border);
		flex: none;
		min-width: 0;
	}
	.top :global(.hash) {
		color: var(--text-3);
		flex: none;
	}
	.title {
		font-size: 16px;
		margin: 0;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		min-width: 0;
	}
	.spacer {
		flex: 1 0 0;
	}
	.mobile {
		display: none;
		margin-left: -8px;
	}
	@media (max-width: 768px) {
		.mobile {
			display: inline-flex;
		}
	}
	.meta {
		color: var(--text-3);
		font-size: 14px;
		font-variant-numeric: tabular-nums;
	}
	.stage {
		flex: 1;
		min-height: 0;
		overflow: hidden;
		padding: 12px;
		display: flex;
		background: var(--bg);
	}
	.empty {
		margin: auto;
		text-align: center;
		color: var(--text-2);
	}
	.empty h2 {
		margin: 0 0 4px;
		color: var(--text);
	}
	.controls {
		display: flex;
		align-items: center;
		justify-content: center;
		flex-wrap: wrap;
		gap: 10px;
		padding: 12px 16px max(12px, env(safe-area-inset-bottom));
		border-top: 1px solid var(--border);
	}
	.warn {
		width: 100%;
		text-align: center;
		margin: 0;
		color: var(--danger);
		font-size: 14px;
	}
</style>
