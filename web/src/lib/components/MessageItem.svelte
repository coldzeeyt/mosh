<script lang="ts">
	import { SmilePlus, Reply, Pencil, Trash2, Download, FileText, RotateCcw, Copy } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { api, fileUrl } from '#lib/api.js';
	import { render, emojiOnly, plain } from '#lib/util/markdown.js';
	import { stamp, shortTime, fullTime, fileSize } from '#lib/util/format.js';
	import { PERMS, type Message } from '#lib/types.js';
	import Avatar from './Avatar.svelte';

	let {
		m,
		grouped,
		serverId,
		editing,
		onreply,
		onedit,
		onemoji,
		onjump
	}: {
		m: Message;
		grouped: boolean;
		serverId: string | null;
		editing: boolean;
		onreply: (m: Message) => void;
		onedit: (m: Message | null) => void;
		onemoji: (e: MouseEvent, m: Message) => void;
		onjump: (id: string) => void;
	} = $props();

	let me = $derived(store.me?.id);
	let mine = $derived(m.author.id === me);
	let canDelete = $derived(mine || store.can(serverId, PERMS.MANAGE_MESSAGES));
	let created = $derived(new Date(m.created_at));
	let name = $derived(store.nameIn(serverId, m.author));
	let color = $derived(store.roleColor(serverId, m.author.id));
	let author = $derived(store.users[m.author.id] ?? m.author);
	let mentionsMe = $derived(store.isMention(m) && !!serverId);

	const ctx = {
		mention: (id: string) => {
			const u = store.users[id];
			return u ? store.nameIn(serverId, u) : null;
		},
		isMe: (id: string) => id === store.me?.id
	};
	let html = $derived(m.content ? render(m.content, ctx) : '');
	let big = $derived(emojiOnly(m.content));

	let draft = $state('');
	$effect(() => {
		if (editing) draft = m.content;
	});

	async function saveEdit() {
		const text = draft.trim();
		if (text === m.content) return onedit(null);
		if (!text && m.attachments.length === 0) return confirmDelete();
		try {
			await api('PATCH', `/channels/${m.channel_id}/messages/${m.id}`, { content: text });
			onedit(null);
		} catch (e) {
			ui.error(e);
		}
	}

	function confirmDelete() {
		ui.open({
			kind: 'confirm',
			title: 'Delete message',
			body: plain(m.content, ctx.mention).slice(0, 200) || 'This message will be removed for everyone.',
			confirm: 'Delete',
			danger: true,
			run: () => api('DELETE', `/channels/${m.channel_id}/messages/${m.id}`)
		});
	}

	async function retry() {
		const b = store.messages[m.channel_id];
		if (b) b.list = b.list.filter((x) => x !== m && x.nonce !== m.nonce);
		try {
			await store.sendMessage(m.channel_id, m.content, { reply_to_id: m.reply_to_id });
		} catch (e) {
			ui.error(e);
		}
	}

	function menu(e: MouseEvent) {
		if (m.pending) return;
		const sel = getSelection()?.toString();
		ui.openMenu(e, [
			{ label: 'Reply', icon: Reply, action: () => onreply(m) },
			...(mine ? [{ label: 'Edit message', icon: Pencil, action: () => onedit(m) }] : []),
			{ label: sel ? 'Copy selection' : 'Copy text', icon: Copy, action: () => navigator.clipboard.writeText(sel || m.content) },
			...(canDelete ? [{ label: '', separator: true }, { label: 'Delete message', icon: Trash2, danger: true, action: confirmDelete }] : [])
		]);
	}

	function editKey(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey) {
			e.preventDefault();
			saveEdit();
		} else if (e.key === 'Escape') {
			e.stopPropagation();
			onedit(null);
		}
	}

	function autosize(el: HTMLTextAreaElement) {
		const fit = () => {
			el.style.height = 'auto';
			el.style.height = Math.min(el.scrollHeight, 300) + 'px';
		};
		fit();
		el.focus();
		el.setSelectionRange(el.value.length, el.value.length);
		el.addEventListener('input', fit);
		return () => el.removeEventListener('input', fit);
	}

	function isImage(ct: string) {
		return /^image\/(png|jpeg|gif|webp)$/.test(ct);
	}
	function fit(w: number | null, h: number | null) {
		if (!w || !h) return { w: undefined, h: undefined };
		const s = Math.min(1, 400 / w, 300 / h);
		return { w: Math.round(w * s), h: Math.round(h * s) };
	}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="msg"
	class:grouped
	class:mention={mentionsMe}
	class:pending={m.pending && !m.failed}
	class:editing
	data-id={m.id}
	oncontextmenu={menu}
>
	{#if m.reply_to}
		<button class="reply-ref" onclick={() => onjump(m.reply_to!.id)}>
			<span class="spine"></span>
			{#if m.reply_to.author}
				<Avatar id={m.reply_to.author.id} name={m.reply_to.author.display_name} src={m.reply_to.author.avatar} size={16} />
				<span class="rname">{store.nameIn(serverId, m.reply_to.author)}</span>
				<span class="rtext">{plain(m.reply_to.content, ctx.mention) || 'Attachment'}</span>
			{:else}
				<span class="rtext muted">Original message was deleted</span>
			{/if}
		</button>
	{/if}
	<div class="row">
		<div class="gutter">
			{#if grouped}
				<time class="hover-time" datetime={m.created_at} title={fullTime(created)}>{shortTime(created)}</time>
			{:else}
				<button class="av" onclick={(e) => ui.openProfile(e, m.author.id, serverId)} aria-label="Profile of {name}">
					<Avatar id={author.id} name={author.display_name} src={author.avatar} size={40} />
				</button>
			{/if}
		</div>
		<div class="main">
			{#if !grouped}
				<div class="meta">
					<button class="author" style:color onclick={(e) => ui.openProfile(e, m.author.id, serverId)}>{name}</button>
					<time datetime={m.created_at} title={fullTime(created)}>{stamp(created)}</time>
				</div>
			{/if}
			{#if editing}
				<textarea class="edit" bind:value={draft} onkeydown={editKey} rows="1" {@attach autosize}></textarea>
				<div class="edit-hint">Enter to save, Escape to cancel</div>
			{:else if m.content}
				<div class="md content" class:big>
					{@html html}{#if m.edited_at}<span class="edited" title={fullTime(new Date(m.edited_at))}> (edited)</span>{/if}
				</div>
			{/if}
			{#if m.failed}
				<div class="failed">
					Not sent.
					<button class="linkish" onclick={retry}><RotateCcw size={13} /> Try again</button>
					<button class="linkish" onclick={() => { const b = store.messages[m.channel_id]; if (b) b.list = b.list.filter((x) => x !== m); }}>Discard</button>
				</div>
			{/if}
			{#each m.attachments as a (a.id)}
				{#if isImage(a.content_type)}
					{@const d = fit(a.width, a.height)}
					<button class="img-att" onclick={() => ui.open({ kind: 'image', src: fileUrl(a.url)!, name: a.filename })} aria-label="Open {a.filename}">
						<img src={fileUrl(a.url)} alt={a.filename} width={d.w} height={d.h} loading="lazy" />
					</button>
				{:else if a.content_type.startsWith('video/')}
					<!-- svelte-ignore a11y_media_has_caption -->
					<video class="media-att" src={fileUrl(a.url)} controls preload="metadata"></video>
				{:else if a.content_type.startsWith('audio/')}
					<div class="file">
						<FileText size={26} />
						<div class="finfo"><span class="fname">{a.filename}</span><audio src={fileUrl(a.url)} controls preload="none"></audio></div>
					</div>
				{:else}
					<div class="file">
						<FileText size={26} />
						<div class="finfo">
							<a class="fname" href={fileUrl(a.url)} download={a.filename}>{a.filename}</a>
							<span class="fsize">{fileSize(a.size)}</span>
						</div>
						<a class="icon-btn" href={fileUrl(a.url)} download={a.filename} aria-label="Download {a.filename}"><Download size={18} /></a>
					</div>
				{/if}
			{/each}
			{#each m.embeds as e (e.url)}
				{#if e.type === 'image' && e.image}
					<a class="img-att" href={e.url} target="_blank" rel="noopener noreferrer nofollow"><img src={e.image} alt="" loading="lazy" referrerpolicy="no-referrer" /></a>
				{:else}
					<div class="embed">
						<div class="etext">
							{#if e.site_name}<div class="site">{e.site_name}</div>{/if}
							{#if e.title}<a class="etitle" href={e.url} target="_blank" rel="noopener noreferrer nofollow">{e.title}</a>{/if}
							{#if e.description}<div class="edesc">{e.description}</div>{/if}
						</div>
						{#if e.image}<img class="ethumb" src={e.image} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={(ev) => ((ev.currentTarget as HTMLElement).style.display = 'none')} />{/if}
					</div>
				{/if}
			{/each}
			{#if m.reactions.length}
				<div class="reactions">
					{#each m.reactions as r (r.emoji)}
						{@const minePick = r.user_ids.includes(me ?? '')}
						<button
							class="react"
							class:mine={minePick}
							title={r.user_ids.map((u) => store.users[u]?.display_name ?? 'someone').slice(0, 10).join(', ')}
							aria-pressed={minePick}
							onclick={() => store.toggleReaction(m, r.emoji).catch(ui.error.bind(ui))}
						>
							<span class="re">{r.emoji}</span><span class="rc">{r.user_ids.length}</span>
						</button>
					{/each}
					<button class="react add" aria-label="Add reaction" onclick={(e) => onemoji(e, m)}><SmilePlus size={16} /></button>
				</div>
			{/if}
		</div>
	</div>
	{#if !m.pending && !editing}
		<div class="tools" role="toolbar" aria-label="Message actions">
			<button class="icon-btn" title="Add reaction" aria-label="Add reaction" onclick={(e) => onemoji(e, m)}><SmilePlus size={17} /></button>
			<button class="icon-btn" title="Reply" aria-label="Reply" onclick={() => onreply(m)}><Reply size={17} /></button>
			{#if mine}<button class="icon-btn" title="Edit" aria-label="Edit" onclick={() => onedit(m)}><Pencil size={16} /></button>{/if}
			{#if canDelete}<button class="icon-btn del" title="Delete" aria-label="Delete" onclick={confirmDelete}><Trash2 size={16} /></button>{/if}
		</div>
	{/if}
</div>

<style>
	.msg {
		position: relative;
		padding: 2px 16px 2px 0;
		margin-top: 14px;
	}
	.msg.grouped {
		margin-top: 0;
	}
	.msg:hover,
	.msg.editing {
		background: var(--bg-hover);
	}
	.msg.mention {
		background: var(--mention-bg);
		box-shadow: inset 3px 0 0 var(--mention-border);
	}
	.msg.pending {
		opacity: 0.6;
	}
	.row {
		display: flex;
	}
	.gutter {
		width: 68px;
		flex: none;
		display: flex;
		justify-content: center;
		padding-top: 2px;
	}
	.av {
		border: 0;
		background: none;
		padding: 0;
		cursor: pointer;
		height: 40px;
	}
	.hover-time {
		visibility: hidden;
		font-size: 13px;
		color: var(--text-3);
		line-height: 22px;
		white-space: nowrap;
	}
	.msg:hover .hover-time {
		visibility: visible;
	}
	.main {
		flex: 1;
		min-width: 0;
	}
	.meta {
		display: flex;
		align-items: baseline;
		gap: 8px;
		flex-wrap: wrap;
	}
	.author {
		border: 0;
		background: none;
		padding: 0;
		font-weight: 600;
		font-size: 15px;
		cursor: pointer;
		color: var(--text);
		font-family: var(--font-display);
	}
	.author:hover {
		text-decoration: underline;
	}
	.meta time {
		font-size: 13px;
		color: var(--text-3);
	}
	.content {
		font-size: 15px;
		line-height: 1.45;
	}
	.content.big {
		font-size: 40px;
		line-height: 1.2;
	}
	.edited {
		font-size: 13px;
		color: var(--text-3);
	}
	.reply-ref {
		display: flex;
		align-items: center;
		gap: 5px;
		margin: 2px 0 2px 34px;
		padding: 0;
		border: 0;
		background: none;
		font-size: 13.5px;
		color: var(--text-2);
		cursor: pointer;
		max-width: calc(100% - 40px);
		text-align: left;
	}
	.spine {
		width: 26px;
		height: 10px;
		border-left: 2px solid var(--border-strong);
		border-top: 2px solid var(--border-strong);
		border-top-left-radius: 5px;
		margin-top: 8px;
		flex: none;
	}
	.rname {
		font-weight: 600;
		white-space: nowrap;
	}
	.rtext {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		min-width: 0;
	}
	.reply-ref:hover .rtext {
		color: var(--text);
	}
	.muted {
		font-style: italic;
	}
	.edit {
		resize: none;
		margin: 2px 0;
		min-height: 38px;
	}
	.edit-hint {
		font-size: 13px;
		color: var(--text-3);
	}
	.failed {
		color: var(--danger);
		font-size: 13.5px;
		display: flex;
		gap: 10px;
		align-items: center;
	}
	.linkish {
		border: 0;
		background: none;
		padding: 0;
		color: var(--link);
		cursor: pointer;
		display: inline-flex;
		align-items: center;
		gap: 3px;
		font-size: 13.5px;
	}
	.img-att {
		display: block;
		margin: 4px 0;
		padding: 0;
		border: 1px solid var(--border);
		background: var(--bg-2);
		cursor: zoom-in;
		max-width: min(400px, 100%);
		width: fit-content;
		border-radius: 2px;
	}
	.img-att img {
		display: block;
		max-width: 100%;
		max-height: 300px;
		height: auto;
		object-fit: contain;
	}
	.media-att {
		display: block;
		max-width: min(480px, 100%);
		max-height: 320px;
		margin: 4px 0;
		background: #000;
	}
	.file {
		display: flex;
		align-items: center;
		gap: 10px;
		margin: 4px 0;
		padding: 10px;
		border: 1px solid var(--border);
		background: var(--bg-2);
		max-width: min(420px, 100%);
		border-radius: 2px;
		color: var(--text-2);
	}
	.finfo {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}
	.fname {
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fsize {
		font-size: 13px;
		color: var(--text-3);
	}
	audio {
		max-width: 100%;
		margin-top: 4px;
	}
	.embed {
		display: flex;
		gap: 12px;
		margin: 4px 0;
		padding: 8px 12px;
		border: 1px solid var(--border);
		border-left: 4px solid var(--border-strong);
		background: var(--bg-2);
		max-width: min(480px, 100%);
		border-radius: 2px;
	}
	.etext {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 3px;
	}
	.site {
		font-size: 13px;
		color: var(--text-3);
	}
	.etitle {
		font-weight: 600;
		overflow-wrap: anywhere;
	}
	.edesc {
		font-size: 14px;
		color: var(--text-2);
		overflow-wrap: anywhere;
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.ethumb {
		width: 80px;
		height: 80px;
		object-fit: cover;
		flex: none;
		border-radius: 2px;
	}
	.reactions {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		margin-top: 4px;
	}
	.react {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		height: 26px;
		padding: 0 7px;
		border: 1px solid var(--border);
		border-radius: 3px;
		background: var(--bg-2);
		cursor: pointer;
		font-size: 14px;
	}
	.react:hover {
		border-color: var(--border-strong);
	}
	.react.mine {
		background: var(--accent-soft);
		border-color: var(--accent);
	}
	.re {
		font-size: 16px;
		line-height: 1;
	}
	.rc {
		font-weight: 600;
		font-size: 13px;
	}
	.react.add {
		color: var(--text-3);
		visibility: hidden;
	}
	.msg:hover .react.add {
		visibility: visible;
	}
	.tools {
		position: absolute;
		right: 12px;
		top: -14px;
		display: none;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		box-shadow: var(--shadow);
	}
	.msg:hover .tools,
	.msg:focus-within .tools {
		display: flex;
	}
	.tools .del:hover {
		color: var(--danger);
	}
	@media (hover: none) {
		.react.add {
			visibility: visible;
		}
		.msg:hover .tools {
			display: none;
		}
	}
	@media (max-width: 600px) {
		.gutter {
			width: 54px;
		}
		.msg {
			padding-right: 8px;
		}
	}
</style>
