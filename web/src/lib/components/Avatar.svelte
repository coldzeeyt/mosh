<script lang="ts">
	import { fileUrl } from '#lib/api.js';
	import { avatarColor, initials } from '#lib/util/format.js';
	import type { Presence } from '#lib/types.js';

	let {
		id,
		name,
		src = null,
		size = 36,
		status = null,
		square = false,
		speaking = false
	}: { id: string; name: string; src?: string | null; size?: number; status?: Presence | null; square?: boolean; speaking?: boolean } = $props();

	let failed = $state(false);
	let url = $derived(failed ? null : fileUrl(src));
	$effect(() => {
		src;
		failed = false;
	});
</script>

<span class="avatar" class:square class:speaking style:width="{size}px" style:height="{size}px" aria-hidden="true">
	{#if url}
		<img src={url} alt="" width={size} height={size} onerror={() => (failed = true)} loading="lazy" />
	{:else}
		<span class="fallback" style:background={avatarColor(id)} style:font-size="{Math.round(size * 0.4)}px">{initials(name)}</span>
	{/if}
	{#if status}
		<span class="dot status-dot {status}" style:width="{Math.max(10, size * 0.3)}px" style:height="{Math.max(10, size * 0.3)}px"></span>
	{/if}
</span>

<style>
	.avatar {
		position: relative;
		display: inline-block;
		flex: none;
	}
	img,
	.fallback {
		width: 100%;
		height: 100%;
		border-radius: 50%;
		object-fit: cover;
		display: block;
	}
	.speaking img,
	.speaking .fallback {
		box-shadow:
			0 0 0 2px var(--avatar-ring, var(--bg)),
			0 0 0 4px var(--speaking);
	}
	.square img,
	.square .fallback {
		border-radius: 6px;
	}
	.fallback {
		display: flex;
		align-items: center;
		justify-content: center;
		color: #fff;
		font-weight: 600;
		user-select: none;
	}
	.dot {
		position: absolute;
		right: -2px;
		bottom: -2px;
		box-shadow: 0 0 0 2px var(--avatar-ring, var(--bg-2));
	}
	.dot.offline {
		background: var(--avatar-ring, var(--bg-2));
	}
</style>
