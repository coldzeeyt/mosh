<script lang="ts">
	import { tick } from 'svelte';
	import { Hash, Menu, Users, AtSign, Phone } from '@lucide/svelte';
	import { voice } from '#lib/voice/engine.svelte.js';
	import CallBar from './CallBar.svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { idCompare, KIND, type Channel, type Message } from '#lib/types.js';
	import { dayLabel } from '#lib/util/format.js';
	import MessageItem from './MessageItem.svelte';
	import Composer from './Composer.svelte';
	import EmojiPicker from './EmojiPicker.svelte';
	import Avatar from './Avatar.svelte';

	let { channel }: { channel: Channel } = $props();

	let scroller: HTMLDivElement | undefined = $state();
	let composer: Composer | undefined = $state();
	let atBottom = true;
	let replyTo = $state<Message | null>(null);
	let editingId = $state<string | null>(null);
	let picker = $state<{ x: number; y: number; m: Message } | null>(null);
	let dragging = $state(false);
	let highlight = $state<string | null>(null);
	let atBottomState = $state(true);

	let sid = $derived(channel.server_id);
	let bucket = $derived(store.messages[channel.id]);
	let list = $derived(bucket?.list ?? []);
	let title = $derived(channel.kind === KIND.TEXT ? channel.name : store.dmName(channel));
	let dmOther = $derived(channel.kind === KIND.DM ? channel.recipients?.find((u) => u.id !== store.me?.id) : undefined);

	// Load history when the channel opens (or after a reconnect cleared it).
	$effect(() => {
		const id = channel.id;
		if (store.ready && !store.messages[id]) {
			store.loadMessages(id).then(() => scrollToBottom());
		}
	});

	// Reset per-channel UI state.
	let prevChannel = '';
	$effect.pre(() => {
		if (channel.id !== prevChannel) {
			prevChannel = channel.id;
			replyTo = null;
			editingId = null;
			atBottom = true;
			tick().then(scrollToBottom);
		}
	});

	// Stick to the bottom as new messages arrive.
	let lastCount = 0;
	$effect.pre(() => {
		const n = list.length;
		const newest = list[n - 1];
		if (n !== lastCount) {
			const wasAtBottom = atBottom;
			const mine = newest?.author.id === store.me?.id;
			lastCount = n;
			tick().then(() => {
				if (wasAtBottom || mine) scrollToBottom();
			});
		}
	});

	// Mark read while looking at the bottom of the channel.
	$effect(() => {
		channel.last_message_id;
		if (atBottomState && document.hasFocus()) store.ack(channel.id);
	});

	function scrollToBottom() {
		if (scroller) scroller.scrollTop = scroller.scrollHeight;
		atBottom = true;
		atBottomState = true;
	}

	async function onscroll() {
		if (!scroller) return;
		const dist = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight;
		atBottom = dist < 40;
		if (atBottom !== atBottomState) atBottomState = atBottom;
		if (scroller.scrollTop < 300 && bucket?.hasMore && !bucket.loading && list.length) {
			const oldest = list.find((m) => !m.pending);
			if (!oldest) return;
			const h = scroller.scrollHeight;
			const top = scroller.scrollTop;
			await store.loadMessages(channel.id, oldest.id);
			await tick();
			// Keep the same messages under the reader's eye.
			scroller.scrollTop = scroller.scrollHeight - h + top;
		}
	}

	function grouped(i: number): boolean {
		if (i === 0) return false;
		const a = list[i - 1],
			b = list[i];
		if (a.author.id !== b.author.id || b.reply_to_id) return false;
		const gap = new Date(b.created_at).getTime() - new Date(a.created_at).getTime();
		return gap < 7 * 60 * 1000 && sameDay(i);
	}
	function sameDay(i: number) {
		return i > 0 && new Date(list[i - 1].created_at).toDateString() === new Date(list[i].created_at).toDateString();
	}

	async function jump(id: string) {
		let el = scroller?.querySelector(`[data-id="${id}"]`);
		if (!el) {
			ui.toast('That message is further back. Scroll up to find it.');
			return;
		}
		el.scrollIntoView({ block: 'center', behavior: 'smooth' });
		highlight = id;
		setTimeout(() => (highlight = null), 1600);
	}

	function editLast() {
		const mine = [...list].reverse().find((m) => m.author.id === store.me?.id && !m.pending);
		if (mine) editingId = mine.id;
	}

	let typers = $derived.by(() => {
		const t = store.typing[channel.id] ?? {};
		return Object.keys(t)
			.filter((u) => u !== store.me?.id)
			.map((u) => {
				const user = store.users[u];
				return user ? store.nameIn(sid, user) : 'Someone';
			});
	});
	let typingText = $derived(
		typers.length === 0 ? '' : typers.length === 1 ? `${typers[0]} is typing…` : typers.length <= 3 ? `${typers.slice(0, -1).join(', ')} and ${typers.at(-1)} are typing…` : 'Several people are typing…'
	);

	// Spoilers and mentions inside rendered markdown.
	function onclick(e: MouseEvent) {
		const t = e.target as HTMLElement;
		const sp = t.closest('.spoiler');
		if (sp && !sp.classList.contains('shown')) {
			sp.classList.add('shown');
			e.preventDefault();
			return;
		}
		const men = t.closest<HTMLElement>('.mention[data-user]');
		if (men) ui.openProfile(e, men.dataset.user!, sid);
	}
	function onkeydown(e: KeyboardEvent) {
		const t = e.target as HTMLElement;
		if ((e.key === 'Enter' || e.key === ' ') && t.classList.contains('spoiler')) {
			t.classList.add('shown');
			e.preventDefault();
		}
	}

	// Long-press opens the message menu on touch screens.
	let pressTimer: ReturnType<typeof setTimeout> | null = null;
	function onpointerdown(e: PointerEvent) {
		if (e.pointerType !== 'touch') return;
		const msg = (e.target as HTMLElement).closest('.msg');
		if (!msg) return;
		const { clientX, clientY } = e;
		pressTimer = setTimeout(() => {
			msg.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX, clientY }));
		}, 500);
	}
	function cancelPress() {
		if (pressTimer) clearTimeout(pressTimer);
		pressTimer = null;
	}

	function ondrop(e: DragEvent) {
		e.preventDefault();
		dragging = false;
		if (e.dataTransfer?.files.length) composer?.drop(e.dataTransfer.files);
	}
</script>

<svelte:window onfocus={() => atBottomState && store.ack(channel.id)} />

<section
	class="chat"
	ondragover={(e) => {
		if (e.dataTransfer?.types.includes('Files')) {
			e.preventDefault();
			dragging = true;
		}
	}}
	ondragleave={(e) => {
		if (e.currentTarget === e.target) dragging = false;
	}}
	{ondrop}
	aria-label={title}
>
	<header class="top">
		<button class="icon-btn mobile" aria-label="Open channels" onclick={() => (ui.leftOpen = true)}><Menu size={20} /></button>
		{#if channel.kind === KIND.TEXT}
			<Hash size={20} class="hash" />
		{:else if dmOther}
			<Avatar id={dmOther.id} name={dmOther.display_name} src={dmOther.avatar} size={24} status={store.presence(dmOther.id)} />
		{:else}
			<AtSign size={19} class="hash" />
		{/if}
		<h1 class="title">{title}</h1>
		{#if channel.topic}<span class="topic" title={channel.topic}>{channel.topic}</span>{/if}
		<span class="spacer"></span>
		{#if (channel.kind === KIND.DM || channel.kind === KIND.GROUP_DM) && voice.channelId !== channel.id}
			<button class="icon-btn" aria-label="Start call" title="Start call" onclick={() => voice.join(channel.id)}><Phone size={19} /></button>
		{/if}
		{#if channel.kind !== KIND.DM}
			<button
				class="icon-btn"
				class:on={ui.showMembers}
				aria-label="Members"
				title="Members"
				aria-pressed={ui.showMembers}
				onclick={() => {
					if (innerWidth <= 1000) ui.rightOpen = true;
					else ui.showMembers = !ui.showMembers;
				}}><Users size={19} /></button
			>
		{/if}
	</header>
	{#if channel.kind === KIND.DM || channel.kind === KIND.GROUP_DM}<CallBar {channel} />{/if}

	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
	<div
		class="messages scroll"
		bind:this={scroller}
		{onscroll}
		{onclick}
		{onkeydown}
		{onpointerdown}
		onpointerup={cancelPress}
		onpointermove={cancelPress}
		onpointercancel={cancelPress}
		role="log"
		aria-live="polite"
	>
		{#if bucket && !bucket.hasMore}
			<div class="intro">
				{#if channel.kind === KIND.TEXT}
					<h2>Welcome to #{channel.name}</h2>
					<p>This is the start of the channel.</p>
				{:else}
					<h2>{title}</h2>
					<p>This is the beginning of your conversation.</p>
				{/if}
			</div>
		{:else if bucket?.loading || !bucket}
			<div class="loading">Loading messages…</div>
		{/if}
		{#each list as m, i (m.nonce ?? m.id)}
			{#if i === 0 || !sameDay(i)}
				<div class="day" role="separator"><span>{dayLabel(new Date(m.created_at))}</span></div>
			{/if}
			<div class:flash={highlight === m.id}>
				<MessageItem
					{m}
					grouped={grouped(i)}
					serverId={sid}
					editing={editingId === m.id}
					onreply={(x) => {
						replyTo = x;
						composer?.focus();
					}}
					onedit={(x) => {
						editingId = x?.id ?? null;
						if (!x) composer?.focus();
					}}
					onemoji={(e, x) => {
						const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
						picker = { x: r.right, y: r.top, m: x };
					}}
					onjump={jump}
				/>
			</div>
		{/each}
		<div class="tail"></div>
	</div>

	<Composer bind:this={composer} {channel} bind:replyTo oneditlast={editLast} />
	<div class="typing" aria-live="polite">{typingText}</div>

	{#if dragging}
		<div class="dropzone">Drop files to upload to {channel.kind === KIND.TEXT ? '#' + channel.name : title}</div>
	{/if}
</section>

{#if picker}
	{@const pm = picker.m}
	<EmojiPicker
		x={picker.x}
		y={picker.y}
		onclose={() => (picker = null)}
		onpick={(e) => {
			const target = pm;
			picker = null;
			if (!target.reactions.find((r) => r.emoji === e)?.user_ids.includes(store.me?.id ?? '')) store.toggleReaction(target, e).catch(ui.error.bind(ui));
		}}
	/>
{/if}

<style>
	.chat {
		position: relative;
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
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		min-width: 0;
		flex-shrink: 1;
	}
	.topic {
		color: var(--text-3);
		font-size: 14px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		border-left: 1px solid var(--border);
		padding-left: 10px;
		min-width: 0;
		flex: 1 1 0;
	}
	.spacer {
		flex: 1 0 0;
	}
	.topic + .spacer {
		flex: 0;
	}
	.mobile {
		display: none;
		margin-left: -8px;
	}
	.messages {
		flex: 1;
		min-height: 0;
		padding: 8px 0 4px;
		overflow-anchor: none;
	}
	.intro {
		padding: 32px 16px 8px;
	}
	.intro h2 {
		font-size: 24px;
		margin-bottom: 4px;
	}
	.intro p {
		margin: 0;
		color: var(--text-2);
	}
	.loading {
		padding: 16px;
		color: var(--text-3);
	}
	.day {
		display: flex;
		align-items: center;
		margin: 18px 16px 4px;
		color: var(--text-3);
		font-size: 13px;
		font-weight: 600;
	}
	.day::before,
	.day::after {
		content: '';
		flex: 1;
		border-top: 1px solid var(--border);
	}
	.day span {
		padding: 0 8px;
	}
	.flash :global(.msg) {
		background: var(--accent-soft);
		transition: background 1s;
	}
	.tail {
		height: 8px;
	}
	.typing {
		height: 22px;
		padding: 2px 18px 0;
		font-size: 13px;
		color: var(--text-2);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		flex: none;
		padding-bottom: env(safe-area-inset-bottom);
		box-sizing: content-box;
	}
	.dropzone {
		position: absolute;
		inset: 8px;
		display: flex;
		align-items: center;
		justify-content: center;
		border: 2px dashed var(--accent);
		background: color-mix(in srgb, var(--bg) 85%, transparent);
		font-size: 18px;
		font-weight: 600;
		text-align: center;
		padding: 16px;
		pointer-events: none;
		z-index: 30;
	}
	@media (max-width: 768px) {
		.mobile {
			display: inline-flex;
		}
		.topic {
			display: none;
		}
		.top {
			padding-left: 12px;
		}
	}
</style>
