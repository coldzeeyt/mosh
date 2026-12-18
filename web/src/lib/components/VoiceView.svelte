<script lang="ts">
	import { Menu, Volume2, Mic, MicOff, Headphones, HeadphoneOff, PhoneOff, Phone } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { mic } from '#lib/voice/audio.svelte.js';
	import type { Channel } from '#lib/types.js';
	import { memberMenu } from './memberMenu.js';
	import Avatar from './Avatar.svelte';

	let { channel }: { channel: Channel } = $props();
	let people = $derived(store.voiceIn(channel.id));
	let joined = $derived(voice.channelId === channel.id);
	let full = $derived(channel.user_limit > 0 && people.length >= channel.user_limit && !joined);
	// Tiles get smaller as the room fills.
	let cols = $derived(people.length <= 1 ? 1 : people.length <= 4 ? 2 : people.length <= 9 ? 3 : 4);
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
			<div class="grid" style:--cols={cols}>
				{#each people as vs (vs.user_id)}
					{@const u = store.users[vs.user_id]}
					{#if u}
						<button class="tile" data-user={vs.user_id} class:speaking={voice.isSpeaking(vs.user_id)} oncontextmenu={(e) => memberMenu(e, u, channel.server_id)} onclick={(e) => ui.openProfile(e, u.id, channel.server_id)}>
							<Avatar id={u.id} name={u.display_name} src={u.avatar} size={80} speaking={voice.isSpeaking(vs.user_id)} />
							<span class="tname">
								{store.nameIn(channel.server_id, u)}
								{#if vs.mute || vs.self_mute}<MicOff size={15} />{/if}
								{#if vs.self_deaf}<HeadphoneOff size={15} />{/if}
							</span>
						</button>
					{/if}
				{/each}
			</div>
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
			<button class="round" class:off={voice.selfMute} aria-pressed={voice.selfMute} title={voice.selfMute ? 'Unmute' : 'Mute'} aria-label={voice.selfMute ? 'Unmute' : 'Mute'} onclick={() => voice.toggleMute()}>
				{#if voice.selfMute}<MicOff size={20} />{:else}<Mic size={20} />{/if}
			</button>
			<button class="round" class:off={voice.selfDeaf} aria-pressed={voice.selfDeaf} title={voice.selfDeaf ? 'Undeafen' : 'Deafen'} aria-label={voice.selfDeaf ? 'Undeafen' : 'Deafen'} onclick={() => voice.toggleDeaf()}>
				{#if voice.selfDeaf}<HeadphoneOff size={20} />{:else}<Headphones size={20} />{/if}
			</button>
			<button class="round hang" title="Disconnect" aria-label="Disconnect" onclick={() => voice.leave()}><PhoneOff size={20} /></button>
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
		overflow: auto;
		padding: 16px;
		display: flex;
	}
	.grid {
		margin: auto;
		width: 100%;
		max-width: 960px;
		display: grid;
		grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
		gap: 10px;
	}
	.tile {
		aspect-ratio: 16 / 10;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 10px;
		border: 1px solid var(--border);
		border-radius: 4px;
		background: var(--bg-2);
		cursor: pointer;
		min-width: 0;
		padding: 8px;
		--avatar-ring: var(--bg-2);
	}
	.tile.speaking {
		border-color: var(--speaking);
		box-shadow: inset 0 0 0 1px var(--speaking);
	}
	.tname {
		display: flex;
		align-items: center;
		gap: 4px;
		max-width: 100%;
		font-weight: 600;
		font-size: 14px;
		overflow: hidden;
		white-space: nowrap;
		text-overflow: ellipsis;
		color: var(--text);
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
	.round {
		width: 46px;
		height: 46px;
		border-radius: 50%;
		border: 1px solid var(--border-strong);
		background: var(--bg-2);
		color: var(--text);
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
	}
	.round:hover {
		background: var(--bg-hover);
	}
	.round.off {
		color: var(--danger);
	}
	.round.hang {
		background: var(--danger);
		border-color: var(--danger);
		color: #fff;
	}
	@media (max-width: 560px) {
		.grid {
			grid-template-columns: repeat(min(var(--cols), 2), minmax(0, 1fr));
		}
		.tile :global(.avatar) {
			width: 56px !important;
			height: 56px !important;
		}
	}
</style>
