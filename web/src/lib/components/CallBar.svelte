<script lang="ts">
	import { Phone, MicOff, BellRing } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { voice } from '#lib/voice/engine.svelte.js';
	import type { Channel } from '#lib/types.js';
	import { memberMenu } from './memberMenu.js';
	import Avatar from './Avatar.svelte';
	import VideoGrid from './VideoGrid.svelte';
	import CallControls from './CallControls.svelte';

	let { channel }: { channel: Channel } = $props();
	let inCall = $derived(store.voiceIn(channel.id));
	let call = $derived(store.calls[channel.id]);
	let ringing = $derived((call?.ringing ?? []).filter((id) => id !== store.me?.id));
	let joined = $derived(voice.channelId === channel.id);
	let active = $derived(inCall.length > 0 || joined);
	let alone = $derived(joined && inCall.length <= 1);
	// Switch to the video layout as soon as anyone shows a camera or a screen.
	let hasVideo = $derived(inCall.some((v) => v.self_video || v.self_stream));
</script>

{#if active}
	<div class="callbar" class:video={hasVideo}>
		{#if hasVideo}
			<div class="videoarea"><VideoGrid people={inCall} serverId={null} /></div>
		{/if}
		<div class="people">
			{#each hasVideo ? [] : inCall as vs (vs.user_id)}
				{@const u = store.users[vs.user_id]}
				{#if u}
					<button class="p" oncontextmenu={(e) => memberMenu(e, u, null)} title={u.display_name}>
						<Avatar id={u.id} name={u.display_name} src={u.avatar} size={56} speaking={voice.isSpeaking(u.id)} />
						<span class="pn">{u.display_name}{#if vs.self_mute}<MicOff size={13} />{/if}</span>
					</button>
				{/if}
			{/each}
			{#each ringing as id (id)}
				{@const u = store.users[id]}
				{#if u}
					<div class="p ring" title="Ringing">
						<Avatar id={u.id} name={u.display_name} src={u.avatar} size={56} />
						<span class="pn">Ringing…</span>
					</div>
				{/if}
			{/each}
		</div>
		<div class="btns">
			{#if joined}
				<CallControls size={19} hangLabel="Hang up">
					{#snippet extra()}
						{#if alone && ringing.length === 0}
							<button class="round" aria-label="Ring again" title="Ring again" onclick={() => store.gateway?.send('call_ring', { channel_id: channel.id })}><BellRing size={19} /></button>
						{/if}
					{/snippet}
				</CallControls>
			{:else}
				<button class="btn primary" onclick={() => voice.join(channel.id)}><Phone size={17} /> Join call</button>
			{/if}
		</div>
	</div>
{/if}

<style>
	.callbar {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		padding: 16px;
		background: var(--bg-2);
		border-bottom: 1px solid var(--border);
		--avatar-ring: var(--bg-2);
	}
	.callbar.video {
		padding: 10px;
	}
	.videoarea {
		width: 100%;
		height: clamp(200px, 46vh, 560px);
		display: flex;
	}
	.people:empty {
		display: none;
	}
	.people {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 16px;
	}
	.p {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		border: 0;
		background: none;
		cursor: default;
		width: 84px;
	}
	.p.ring {
		opacity: 0.55;
	}
	.pn {
		display: flex;
		align-items: center;
		gap: 3px;
		max-width: 100%;
		font-size: 13px;
		color: var(--text-2);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.btns {
		display: flex;
		gap: 10px;
	}
</style>
