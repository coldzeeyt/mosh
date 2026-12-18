<script lang="ts">
	import { MicOff, HeadphoneOff, Video } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import { voiceSettings } from '#lib/voice/settings.svelte.js';
	import type { VoiceState } from '#lib/types.js';
	import { memberMenu } from './memberMenu.js';
	import Avatar from './Avatar.svelte';

	let { vs }: { vs: VoiceState } = $props();
	let user = $derived(store.users[vs.user_id]);
	let name = $derived(user ? store.nameIn(vs.server_id, user) : 'Unknown');
	let localMuted = $derived(voiceSettings.isLocallyMuted(vs.user_id));
</script>

{#if user}
	<button
		class="vu"
		onclick={(e) => ui.openProfile(e, vs.user_id, vs.server_id)}
		oncontextmenu={(e) => memberMenu(e, user, vs.server_id)}
	>
		<Avatar id={user.id} name={name} src={user.avatar} size={24} speaking={voice.isSpeaking(vs.user_id)} />
		<span class="n">{name}</span>
		<span class="flags">
			{#if vs.mute}<span title="Server muted" class="srv"><MicOff size={15} /></span>
			{:else if vs.self_mute || localMuted}<span title={localMuted ? 'Muted for you' : 'Muted'}><MicOff size={15} /></span>{/if}
			{#if vs.self_deaf}<span title="Deafened"><HeadphoneOff size={15} /></span>{/if}
			{#if vs.self_video}<span title="Camera on"><Video size={15} /></span>{/if}
			{#if vs.self_stream}<span class="live-badge">LIVE</span>{/if}
		</span>
	</button>
{/if}

<style>
	.vu {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 4px 8px 4px 30px;
		border: 0;
		border-radius: 3px;
		background: none;
		color: var(--text-2);
		cursor: pointer;
		text-align: left;
		font-size: 14px;
	}
	.vu:hover {
		background: var(--bg-hover);
		color: var(--text);
	}
	.n {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.flags {
		display: flex;
		align-items: center;
		gap: 3px;
		color: var(--text-3);
	}
	.srv {
		color: var(--danger);
	}
</style>
