<script lang="ts">
	import { Settings, Mic, MicOff, Headphones, HeadphoneOff } from '@lucide/svelte';
	import { voice } from '#lib/voice/engine.svelte.js';
	import VoicePanel from './VoicePanel.svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import Avatar from './Avatar.svelte';
	import type { Status } from '#lib/types.js';

	const labels: Record<Status, string> = { online: 'Online', idle: 'Idle', dnd: 'Do not disturb', invisible: 'Invisible' };

	function statusMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		ui.openMenu(
			{ clientX: r.left, clientY: r.top - 170 },
			(Object.keys(labels) as Status[]).map((s) => ({
				label: labels[s],
				checked: store.me?.status === s,
				action: () => store.setStatus(s)
			}))
		);
	}

	let connLabel = $derived(
		store.connection === 'connected' ? null : store.connection === 'offline' ? 'Offline' : store.connection === 'connecting' ? 'Connecting…' : 'Reconnecting…'
	);
</script>

<VoicePanel />
{#if store.me}
	<div class="panel">
		<button class="who" onclick={statusMenu} aria-label="Set status" title="Set status">
			<Avatar id={store.me.id} name={store.me.display_name} src={store.me.avatar} size={34} status={store.presence(store.me.id)} />
			<span class="names">
				<span class="dn">{store.me.display_name}</span>
				<span class="sub" class:warn={!!connLabel}>{connLabel ?? "@" + store.me.username}</span>
			</span>
		</button>
		<button
			class="icon-btn"
			class:off={voice.selfMute || voice.serverMuted}
			aria-label={voice.selfMute ? 'Unmute' : 'Mute'}
			title={voice.serverMuted ? 'Muted by a moderator' : voice.selfMute ? 'Unmute' : 'Mute'}
			aria-pressed={voice.selfMute}
			onclick={() => voice.toggleMute()}
		>
			{#if voice.selfMute || voice.serverMuted}<MicOff size={18} />{:else}<Mic size={18} />{/if}
		</button>
		<button
			class="icon-btn"
			class:off={voice.selfDeaf}
			aria-label={voice.selfDeaf ? 'Undeafen' : 'Deafen'}
			title={voice.selfDeaf ? 'Undeafen' : 'Deafen'}
			aria-pressed={voice.selfDeaf}
			onclick={() => voice.toggleDeaf()}
		>
			{#if voice.selfDeaf}<HeadphoneOff size={18} />{:else}<Headphones size={18} />{/if}
		</button>
		<button class="icon-btn" aria-label="User settings" title="User settings" onclick={() => ui.open({ kind: 'user-settings' })}>
			<Settings size={18} />
		</button>
	</div>
{/if}

<style>
	.panel {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 6px 8px;
		border-top: 1px solid var(--border);
		background: var(--bg-3);
		--avatar-ring: var(--bg-3);
		padding-bottom: max(6px, env(safe-area-inset-bottom));
	}
	.who {
		display: flex;
		align-items: center;
		gap: 8px;
		flex: 1;
		min-width: 0;
		padding: 3px 4px;
		border: 0;
		background: none;
		border-radius: 3px;
		cursor: pointer;
		text-align: left;
	}
	.who:hover {
		background: var(--bg-hover);
	}
	.names {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.dn {
		font-weight: 600;
		font-size: 14px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.sub {
		font-size: 13px;
		color: var(--text-3);
		white-space: nowrap;
	}
	.off {
		color: var(--danger);
	}
	.sub.warn {
		color: var(--idle);
	}
</style>
