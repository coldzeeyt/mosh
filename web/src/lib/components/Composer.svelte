<script lang="ts">
	import { Plus, X, SmilePlus, FileText, SendHorizontal } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { upload } from '#lib/api.js';
	import { plain } from '#lib/util/markdown.js';
	import { fileSize } from '#lib/util/format.js';
	import { PERMS, KIND, type Attachment, type Channel, type Message, type User } from '#lib/types.js';
	import Avatar from './Avatar.svelte';
	import EmojiPicker from './EmojiPicker.svelte';

	let {
		channel,
		replyTo = $bindable(),
		oneditlast
	}: { channel: Channel; replyTo: Message | null; oneditlast: () => void } = $props();

	interface Pending {
		key: number;
		file: File;
		progress: number;
		att: Attachment | null;
		error: string | null;
		preview: string | null;
		abort: AbortController;
	}

	const drafts: Record<string, string> = {};
	let text = $state('');
	let files = $state<Pending[]>([]);
	let ta: HTMLTextAreaElement | undefined = $state();
	let fileInput: HTMLInputElement | undefined = $state();
	let picker = $state<{ x: number; y: number } | null>(null);
	let n = 0;

	let sid = $derived(channel.server_id);
	let canSend = $derived(store.can(sid, PERMS.SEND_MESSAGES));
	let canAttach = $derived(store.can(sid, PERMS.ATTACH_FILES));
	let mutedUntil = $derived.by(() => {
		const m = store.member(sid, store.me?.id ?? '');
		return m?.muted_until && new Date(m.muted_until) > new Date() && !store.can(sid, PERMS.MUTE_MEMBERS) ? new Date(m.muted_until) : null;
	});
	let placeholder = $derived(channel.kind === KIND.TEXT ? `Message #${channel.name}` : `Message ${store.dmName(channel)}`);

	// Keep a draft per channel.
	let lastId = '';
	$effect.pre(() => {
		const id = channel.id;
		if (id !== lastId) {
			if (lastId) drafts[lastId] = text;
			text = drafts[id] ?? '';
			lastId = id;
			files = [];
			queueMicrotask(() => {
				fit();
				if (matchMedia('(hover: hover)').matches) ta?.focus();
			});
		}
	});

	$effect(() => {
		if (replyTo) ta?.focus();
	});

	// ---------- @mention autocomplete ----------
	let mentionQuery = $state<string | null>(null);
	let mentionIndex = $state(0);
	let candidates = $derived.by<User[]>(() => {
		if (mentionQuery === null) return [];
		const q = mentionQuery.toLowerCase();
		const pool: User[] = sid ? Object.values(store.members[sid] ?? {}).map((m) => m.user) : (channel.recipients ?? []);
		return pool
			.filter((u) => u.username.toLowerCase().startsWith(q) || store.nameIn(sid, u).toLowerCase().startsWith(q))
			.slice(0, 8);
	});

	function updateMention() {
		if (!ta) return;
		const before = text.slice(0, ta.selectionStart);
		const m = /(^|\s)@([\w.]{0,32})$/.exec(before);
		mentionQuery = m ? m[2] : null;
		mentionIndex = 0;
	}

	function pickMention(u: User) {
		if (!ta) return;
		const pos = ta.selectionStart;
		const before = text.slice(0, pos).replace(/@([\w.]{0,32})$/, `@${u.username} `);
		text = before + text.slice(pos);
		mentionQuery = null;
		queueMicrotask(() => {
			ta!.focus();
			ta!.setSelectionRange(before.length, before.length);
		});
	}

	/** Turn @username into <@id> for people who can see this channel. */
	function encodeMentions(s: string): string {
		const pool: User[] = sid ? Object.values(store.members[sid] ?? {}).map((m) => m.user) : (channel.recipients ?? []);
		const byName = new Map(pool.map((u) => [u.username.toLowerCase(), u.id]));
		return s.replace(/(^|[\s(])@([\w.]{2,32})/g, (all, pre, name) => {
			const id = byName.get(name.toLowerCase().replace(/\.$/, ''));
			return id ? `${pre}<@${id}>${name.endsWith('.') ? '.' : ''}` : all;
		});
	}

	// ---------- files ----------
	function addFiles(list: FileList | File[]) {
		if (!canAttach) return;
		for (const file of Array.from(list)) {
			if (files.length >= 10) {
				ui.toast('Up to 10 files per message', true);
				break;
			}
			const p: Pending = {
				key: ++n,
				file,
				progress: 0,
				att: null,
				error: null,
				preview: file.type.startsWith('image/') ? URL.createObjectURL(file) : null,
				abort: new AbortController()
			};
			files.push(p);
			const item = files[files.length - 1];
			upload<Attachment>('/attachments', file, (pr) => (item.progress = pr), p.abort.signal)
				.then((a) => (item.att = a))
				.catch((e) => (item.error = e.message));
		}
	}
	function removeFile(p: Pending) {
		p.abort.abort();
		if (p.preview) URL.revokeObjectURL(p.preview);
		files = files.filter((f) => f.key !== p.key);
	}

	let uploading = $derived(files.some((f) => !f.att && !f.error));

	// ---------- send ----------
	async function send() {
		const content = encodeMentions(text.trim());
		const ready = files.filter((f) => f.att);
		if (!content && ready.length === 0) return;
		if (uploading) {
			ui.toast('Wait for the files to finish uploading');
			return;
		}
		if (content.length > 4000) {
			ui.toast('Messages can be up to 4000 characters', true);
			return;
		}
		const reply = replyTo;
		text = '';
		drafts[channel.id] = '';
		replyTo = null;
		const atts = ready.map((f) => f.att!);
		files = [];
		store.typingStop(channel.id);
		queueMicrotask(fit);
		try {
			await store.sendMessage(channel.id, content, { reply_to_id: reply?.id, attachment_ids: atts.map((a) => a.id), attachments: atts });
		} catch (e) {
			ui.error(e);
		}
	}

	function key(e: KeyboardEvent) {
		if (candidates.length) {
			if (e.key === 'ArrowDown') {
				e.preventDefault();
				mentionIndex = (mentionIndex + 1) % candidates.length;
				return;
			}
			if (e.key === 'ArrowUp') {
				e.preventDefault();
				mentionIndex = (mentionIndex - 1 + candidates.length) % candidates.length;
				return;
			}
			if (e.key === 'Enter' || e.key === 'Tab') {
				e.preventDefault();
				pickMention(candidates[mentionIndex]);
				return;
			}
			if (e.key === 'Escape') {
				mentionQuery = null;
				return;
			}
		}
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			send();
		} else if (e.key === 'Escape' && replyTo) {
			replyTo = null;
		} else if (e.key === 'ArrowUp' && !text) {
			e.preventDefault();
			oneditlast();
		}
	}

	function fit() {
		if (!ta) return;
		ta.style.height = 'auto';
		ta.style.height = Math.min(ta.scrollHeight, 240) + 'px';
	}

	function oninput() {
		fit();
		updateMention();
		if (text.trim()) store.typingStart(channel.id);
	}

	function onpaste(e: ClipboardEvent) {
		const fl = e.clipboardData?.files;
		if (fl && fl.length) {
			e.preventDefault();
			addFiles(fl);
		}
	}

	export function focus() {
		ta?.focus();
	}
	export function drop(fl: FileList) {
		addFiles(fl);
	}
</script>

<div class="composer">
	{#if candidates.length}
		<ul class="mentions" role="listbox" aria-label="Members">
			{#each candidates as u, i (u.id)}
				<li>
					<button role="option" aria-selected={i === mentionIndex} class:sel={i === mentionIndex} onmousedown={(e) => { e.preventDefault(); pickMention(u); }}>
						<Avatar id={u.id} name={u.display_name} src={u.avatar} size={22} />
						<span class="mn">{store.nameIn(sid, u)}</span>
						<span class="mu">@{u.username}</span>
					</button>
				</li>
			{/each}
		</ul>
	{/if}
	{#if replyTo}
		<div class="replybar">
			<span class="rb-text">Replying to <strong>{store.nameIn(sid, replyTo.author)}</strong> <span class="rb-quote">{plain(replyTo.content, (id) => store.users[id]?.display_name ?? null)}</span></span>
			<button class="icon-btn" aria-label="Cancel reply" onclick={() => (replyTo = null)}><X size={16} /></button>
		</div>
	{/if}
	{#if files.length}
		<div class="files">
			{#each files as f (f.key)}
				<div class="chip" class:err={!!f.error}>
					{#if f.preview}<img src={f.preview} alt="" />{:else}<FileText size={28} />{/if}
					<div class="cinfo">
						<span class="cname">{f.file.name}</span>
						<span class="csub">{f.error ?? (f.att ? fileSize(f.file.size) : `Uploading ${Math.round(f.progress * 100)}%`)}</span>
						{#if !f.att && !f.error}<span class="bar"><span style:width="{f.progress * 100}%"></span></span>{/if}
					</div>
					<button class="icon-btn" aria-label="Remove {f.file.name}" onclick={() => removeFile(f)}><X size={15} /></button>
				</div>
			{/each}
		</div>
	{/if}
	{#if mutedUntil}
		<div class="blocked">You are timed out until {mutedUntil.toLocaleString()}.</div>
	{:else if !canSend}
		<div class="blocked">You can't send messages in this channel.</div>
	{:else}
		<div class="box">
			{#if canAttach}
				<button class="icon-btn" aria-label="Attach files" title="Attach files" onclick={() => fileInput?.click()}><Plus size={20} /></button>
				<input bind:this={fileInput} type="file" multiple hidden onchange={(e) => { const t = e.currentTarget; if (t.files) addFiles(t.files); t.value = ''; }} />
			{/if}
			<textarea
				bind:this={ta}
				bind:value={text}
				rows="1"
				{placeholder}
				aria-label={placeholder}
				onkeydown={key}
				{oninput}
				onclick={updateMention}
				onblur={() => setTimeout(() => (mentionQuery = null), 150)}
				{onpaste}
				maxlength={6000}
			></textarea>
			<button class="icon-btn" aria-label="Emoji" title="Emoji" onclick={(e) => { const r = e.currentTarget.getBoundingClientRect(); picker = { x: r.right, y: r.top }; }}><SmilePlus size={20} /></button>
			<button class="icon-btn send" aria-label="Send" title="Send" onclick={send} disabled={!text.trim() && !files.some((f) => f.att)}><SendHorizontal size={19} /></button>
		</div>
	{/if}
</div>

{#if picker}
	<EmojiPicker
		x={picker.x}
		y={picker.y}
		onclose={() => (picker = null)}
		onpick={(e) => {
			const pos = ta?.selectionStart ?? text.length;
			text = text.slice(0, pos) + e + text.slice(pos);
			picker = null;
			queueMicrotask(() => {
				ta?.focus();
				ta?.setSelectionRange(pos + e.length, pos + e.length);
			});
		}}
	/>
{/if}

<style>
	.composer {
		position: relative;
		padding: 0 16px;
		flex: none;
	}
	.box {
		display: flex;
		align-items: flex-end;
		gap: 2px;
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		background: var(--bg-input);
		padding: 3px;
	}
	.box:focus-within {
		border-color: var(--accent);
	}
	textarea {
		flex: 1;
		border: 0;
		resize: none;
		background: transparent;
		min-height: 32px;
		max-height: 240px;
		padding: 5px 4px;
		line-height: 1.4;
	}
	textarea:focus {
		outline: none;
	}
	.send {
		display: none;
	}
	.send:disabled {
		opacity: 0.4;
	}
	@media (hover: none), (max-width: 600px) {
		.send {
			display: inline-flex;
			color: var(--accent);
		}
	}
	.replybar {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 4px 4px 4px 10px;
		border: 1px solid var(--border-strong);
		border-bottom: 0;
		background: var(--bg-2);
		font-size: 14px;
		color: var(--text-2);
	}
	.rb-text {
		flex: 1;
		min-width: 0;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.rb-quote {
		color: var(--text-3);
		margin-left: 4px;
	}
	.files {
		display: flex;
		gap: 8px;
		overflow-x: auto;
		padding: 8px;
		border: 1px solid var(--border-strong);
		border-bottom: 0;
		background: var(--bg-2);
	}
	.chip {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 6px;
		border: 1px solid var(--border);
		background: var(--bg);
		width: 230px;
		flex: none;
		border-radius: 2px;
	}
	.chip.err {
		border-color: var(--danger);
	}
	.chip img {
		width: 40px;
		height: 40px;
		object-fit: cover;
		border-radius: 2px;
	}
	.cinfo {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.cname {
		font-size: 13.5px;
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.csub {
		font-size: 13px;
		color: var(--text-3);
	}
	.chip.err .csub {
		color: var(--danger);
	}
	.bar {
		height: 3px;
		background: var(--bg-active);
	}
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.blocked {
		padding: 10px 12px;
		border: 1px solid var(--border);
		background: var(--bg-2);
		color: var(--text-2);
		font-size: 14px;
		border-radius: 3px;
	}
	.mentions {
		position: absolute;
		left: 16px;
		right: 16px;
		bottom: 100%;
		margin: 0 0 4px;
		padding: 4px 0;
		list-style: none;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		box-shadow: var(--shadow);
		z-index: 20;
	}
	.mentions button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 5px 10px;
		border: 0;
		background: none;
		cursor: pointer;
		text-align: left;
	}
	.mentions button.sel {
		background: var(--bg-active);
	}
	.mn {
		font-weight: 600;
	}
	.mu {
		color: var(--text-3);
		font-size: 13.5px;
	}
	@media (max-width: 600px) {
		.composer {
			padding: 0 8px;
		}
	}
</style>
