<script lang="ts">
	import { goto } from '$app/navigation';
	import { Copy, Check, X } from '@lucide/svelte';
	import { store } from '#lib/store.svelte.js';
	import { ui } from '#lib/ui.svelte.js';
	import { api } from '#lib/api.js';
	import { KIND, type Channel, type FullServer, type Invite, type User } from '#lib/types.js';
	import Modal from './Modal.svelte';
	import Avatar from './Avatar.svelte';
	import UserSettings from './UserSettings.svelte';
	import ServerSettings from './ServerSettings.svelte';

	let busy = $state(false);
	let err = $state('');

	async function run(fn: () => Promise<void>) {
		busy = true;
		err = '';
		try {
			await fn();
		} catch (e) {
			err = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}

	$effect(() => {
		ui.dialog;
		err = '';
		busy = false;
	});

	// ---- add server ----
	let newName = $state('');
	let inviteInput = $state('');
	function inviteCode(s: string) {
		const t = s.trim();
		const m = /invite\/([A-Za-z0-9]+)/.exec(t);
		return m ? m[1] : t;
	}

	// ---- invite ----
	let invite = $state<Invite | null>(null);
	let copied = $state(false);
	let maxAge = $state('604800');
	let maxUses = $state('0');
	async function makeInvite(sid: string) {
		await run(async () => {
			invite = await api<Invite>('POST', `/servers/${sid}/invites`, { max_age: Number(maxAge), max_uses: Number(maxUses) });
		});
	}
	let inviteUrl = $derived(invite ? `${location.origin}/invite/${invite.code}` : '');
	$effect(() => {
		const d = ui.dialog;
		if (d?.kind === 'invite') {
			invite = null;
			copied = false;
			makeInvite(d.serverId);
		}
	});

	// ---- new DM ----
	let dmQuery = $state('');
	let dmPicked = $state<User[]>([]);
	let dmFound = $state<User | null>(null);
	let knownUsers = $derived.by(() => {
		const q = dmQuery.trim().toLowerCase().replace(/^@/, '');
		if (!q) return [];
		const all = Object.values(store.users).filter((u) => u.id !== store.me?.id && !dmPicked.some((p) => p.id === u.id));
		return all.filter((u) => u.username.toLowerCase().includes(q) || u.display_name.toLowerCase().includes(q)).slice(0, 6);
	});
	async function lookup() {
		const q = dmQuery.trim().replace(/^@/, '');
		if (!q) return;
		await run(async () => {
			const u = await api<User>('GET', `/users/lookup?username=${encodeURIComponent(q)}`);
			if (u.id === store.me?.id) throw new Error("That's you");
			if (!dmPicked.some((p) => p.id === u.id)) dmPicked.push(u);
			dmQuery = '';
		}).then(() => {
			if (err.includes('Not found')) err = `No one is called "${q}"`;
		});
	}

	// ---- channel ----
	let chName = $state('');
	let chTopic = $state('');
	let chKind = $state<number>(KIND.TEXT);
	let chParent = $state<string>('');
	let chBitrate = $state(64);
	let chLimit = $state(0);
	$effect(() => {
		const d = ui.dialog;
		if (d?.kind === 'channel') {
			const c = d.channelId ? store.channels[d.channelId] : null;
			chName = c?.name ?? '';
			chTopic = c?.topic ?? '';
			chKind = c?.kind ?? d.type ?? KIND.TEXT;
			chParent = c?.parent_id ?? d.parentId ?? '';
			chBitrate = Math.round((c?.bitrate ?? 64000) / 1000);
			chLimit = c?.user_limit ?? 0;
		}
		if (d?.kind === 'add-server') {
			newName = store.me ? `${store.me.display_name}'s server` : '';
			inviteInput = '';
		}
		if (d?.kind === 'new-dm') {
			dmQuery = '';
			dmPicked = [];
		}
	});

	// ---- timeout ----
	let minutes = $state('60');
</script>

{#if ui.dialog?.kind === 'add-server'}
	<Modal title="Add a server" onclose={() => ui.close()}>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				run(async () => {
					const s = await api<FullServer>('POST', '/servers', { name: newName });
					ui.close();
					const first = s.channels.find((c) => c.kind === KIND.TEXT);
					goto(`/channels/${s.id}${first ? '/' + first.id : ''}`);
				});
			}}
		>
			<h3 class="sub">Create your own</h3>
			<div class="field">
				<label for="sname">Server name</label>
				<input id="sname" type="text" bind:value={newName} maxlength="100" required />
			</div>
			<button class="btn primary" disabled={busy || !newName.trim()}>Create server</button>
		</form>
		<hr />
		<form
			onsubmit={(e) => {
				e.preventDefault();
				run(async () => {
					const s = await api<FullServer>('POST', `/invites/${inviteCode(inviteInput)}`, {});
					ui.close();
					goto(`/channels/${s.id}`);
				});
			}}
		>
			<h3 class="sub">Join with an invite</h3>
			<div class="field">
				<label for="inv">Invite link or code</label>
				<input id="inv" type="text" bind:value={inviteInput} placeholder="{location.origin}/invite/aB3dE5fG" required />
			</div>
			<button class="btn" disabled={busy || !inviteInput.trim()}>Join server</button>
		</form>
		{#if err}<p class="error">{err}</p>{/if}
	</Modal>
{:else if ui.dialog?.kind === 'invite'}
	{@const sid = ui.dialog.serverId}
	<Modal title="Invite people to {store.servers[sid]?.name ?? 'server'}" onclose={() => ui.close()}>
		<div class="field">
			<label for="ilink">Invite link</label>
			<div class="copyrow">
				<input id="ilink" type="text" readonly value={inviteUrl} onfocus={(e) => e.currentTarget.select()} />
				<button
					class="btn primary"
					disabled={!invite}
					onclick={async () => {
						await navigator.clipboard.writeText(inviteUrl);
						copied = true;
						setTimeout(() => (copied = false), 2000);
					}}
				>
					{#if copied}<Check size={16} /> Copied{:else}<Copy size={16} /> Copy{/if}
				</button>
			</div>
		</div>
		<div class="row2">
			<div class="field">
				<label for="age">Expires after</label>
				<select id="age" bind:value={maxAge} onchange={() => makeInvite(sid)}>
					<option value="1800">30 minutes</option>
					<option value="3600">1 hour</option>
					<option value="86400">1 day</option>
					<option value="604800">7 days</option>
					<option value="0">Never</option>
				</select>
			</div>
			<div class="field">
				<label for="uses">Max uses</label>
				<select id="uses" bind:value={maxUses} onchange={() => makeInvite(sid)}>
					<option value="0">No limit</option>
					<option value="1">1 use</option>
					<option value="5">5 uses</option>
					<option value="10">10 uses</option>
					<option value="25">25 uses</option>
					<option value="100">100 uses</option>
				</select>
			</div>
		</div>
		{#if err}<p class="error">{err}</p>{/if}
	</Modal>
{:else if ui.dialog?.kind === 'new-dm'}
	<Modal title="New message" onclose={() => ui.close()}>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				if (dmQuery.trim()) lookup();
			}}
		>
			<div class="field">
				<label for="dmq">Add people by username</label>
				<div class="copyrow">
					<input id="dmq" type="text" bind:value={dmQuery} placeholder="username" autocomplete="off" />
					<button class="btn" disabled={busy || !dmQuery.trim()}>Add</button>
				</div>
			</div>
		</form>
		{#if knownUsers.length}
			<ul class="pick">
				{#each knownUsers as u (u.id)}
					<li>
						<button
							onclick={() => {
								dmPicked.push(u);
								dmQuery = '';
							}}
						>
							<Avatar id={u.id} name={u.display_name} src={u.avatar} size={26} />
							<span>{u.display_name}</span><span class="muted">@{u.username}</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}
		{#if dmPicked.length}
			<div class="chips">
				{#each dmPicked as u (u.id)}
					<span class="chip">
						{u.display_name}
						<button aria-label="Remove {u.display_name}" onclick={() => (dmPicked = dmPicked.filter((x) => x.id !== u.id))}><X size={13} /></button>
					</span>
				{/each}
			</div>
		{/if}
		{#if err}<p class="error">{err}</p>{/if}
		{#snippet footer()}
			<button class="btn" onclick={() => ui.close()}>Cancel</button>
			<button
				class="btn primary"
				disabled={busy || dmPicked.length === 0}
				onclick={() =>
					run(async () => {
						const c = await store.openDm(dmPicked.map((u) => u.id));
						ui.close();
						goto(`/channels/@me/${c.id}`);
					})}>{dmPicked.length > 1 ? 'Create group' : 'Open chat'}</button
			>
		{/snippet}
	</Modal>
{:else if ui.dialog?.kind === 'channel'}
	{@const d = ui.dialog}
	{@const editing = d.channelId ? store.channels[d.channelId] : null}
	{@const isCat = chKind === KIND.CATEGORY}
	{@const cats = store.serverChannels(d.serverId).filter((c) => c.kind === KIND.CATEGORY)}
	<Modal title={editing ? (isCat ? 'Edit category' : 'Edit channel') : isCat ? 'Create category' : 'Create channel'} onclose={() => ui.close()}>
		<form
			id="chform"
			onsubmit={(e) => {
				e.preventDefault();
				run(async () => {
					const body: Record<string, unknown> = { name: chName, topic: chTopic, kind: chKind, parent_id: isCat ? null : chParent || null };
					if (chKind === KIND.VOICE) {
						body.bitrate = chBitrate * 1000;
						body.user_limit = chLimit;
					}
					if (editing) {
						await api('PATCH', `/channels/${editing.id}`, body);
						ui.close();
					} else {
						const c = await api<Channel>('POST', `/servers/${d.serverId}/channels`, body);
						ui.close();
						if (c.kind === KIND.TEXT) goto(`/channels/${d.serverId}/${c.id}`);
					}
				});
			}}
		>
			{#if !editing && !isCat}
				<fieldset class="kinds">
					<legend class="label">Type</legend>
					<label class="check"><input type="radio" bind:group={chKind} value={KIND.TEXT} /> <span>Text: messages, images, links</span></label>
					<label class="check"><input type="radio" bind:group={chKind} value={KIND.VOICE} /> <span>Voice: talk, video and screen share</span></label>
				</fieldset>
			{/if}
			<div class="field">
				<label for="chn">Name</label>
				<input id="chn" type="text" bind:value={chName} maxlength="100" required placeholder={isCat ? 'Category name' : chKind === KIND.TEXT ? 'new-channel' : 'Lounge'} />
			</div>
			{#if chKind === KIND.TEXT}
				<div class="field">
					<label for="cht">Topic</label>
					<input id="cht" type="text" bind:value={chTopic} maxlength="1024" />
				</div>
			{/if}
			{#if chKind === KIND.VOICE}
				<div class="field">
					<label for="chb">Audio quality: {chBitrate} kbps</label>
					<input id="chb" type="range" min="8" max="128" step="8" bind:value={chBitrate} />
				</div>
				<div class="field">
					<label for="chl">User limit: {chLimit === 0 ? 'No limit' : chLimit}</label>
					<input id="chl" type="range" min="0" max="99" step="1" bind:value={chLimit} />
				</div>
			{/if}
			{#if !isCat && cats.length}
				<div class="field">
					<label for="chp">Category</label>
					<select id="chp" bind:value={chParent}>
						<option value="">No category</option>
						{#each cats as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
					</select>
				</div>
			{/if}
		</form>
		{#if err}<p class="error">{err}</p>{/if}
		{#snippet footer()}
			<button class="btn" onclick={() => ui.close()}>Cancel</button>
			<button class="btn primary" form="chform" disabled={busy || !chName.trim()}>{editing ? 'Save' : 'Create'}</button>
		{/snippet}
	</Modal>
{:else if ui.dialog?.kind === 'confirm'}
	{@const d = ui.dialog}
	<Modal title={d.title} onclose={() => ui.close()} width={420}>
		<p class="body">{d.body}</p>
		{#if err}<p class="error">{err}</p>{/if}
		{#snippet footer()}
			<button class="btn" onclick={() => ui.close()}>Cancel</button>
			<button
				class="btn primary"
				class:danger={d.danger}
				class:solid={d.danger}
				disabled={busy}
				onclick={() =>
					run(async () => {
						await d.run();
						ui.close();
					})}>{d.confirm}</button
			>
		{/snippet}
	</Modal>
{:else if ui.dialog?.kind === 'timeout'}
	{@const d = ui.dialog}
	{@const u = store.users[d.userId]}
	{@const current = store.member(d.serverId, d.userId)?.muted_until}
	<Modal title="Time out {u ? store.nameIn(d.serverId, u) : ''}" onclose={() => ui.close()} width={400}>
		<p class="body">They can read but not send messages until the timeout ends.</p>
		<div class="field">
			<label for="tm">Length</label>
			<select id="tm" bind:value={minutes}>
				<option value="5">5 minutes</option>
				<option value="60">1 hour</option>
				<option value="1440">1 day</option>
				<option value="10080">1 week</option>
			</select>
		</div>
		{#if err}<p class="error">{err}</p>{/if}
		{#snippet footer()}
			{#if current && new Date(current) > new Date()}
				<button class="btn" disabled={busy} onclick={() => run(async () => { await api('PATCH', `/servers/${d.serverId}/members/${d.userId}`, { muted_until: null }); ui.close(); })}>Remove timeout</button>
			{/if}
			<button class="btn" onclick={() => ui.close()}>Cancel</button>
			<button
				class="btn primary"
				disabled={busy}
				onclick={() =>
					run(async () => {
						const until = new Date(Date.now() + Number(minutes) * 60000).toISOString();
						await api('PATCH', `/servers/${d.serverId}/members/${d.userId}`, { muted_until: until });
						ui.close();
					})}>Time out</button
			>
		{/snippet}
	</Modal>
{:else if ui.dialog?.kind === 'image'}
	{@const d = ui.dialog}
	<!-- svelte-ignore a11y_click_events_have_key_events -->
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="viewer" onclick={() => ui.close()} onkeydown={(e) => e.key === 'Escape' && ui.close()}>
		<img src={d.src} alt={d.name} />
		<div class="vbar">
			<a href={d.src} target="_blank" rel="noopener noreferrer" onclick={(e) => e.stopPropagation()}>Open original</a>
			<button class="icon-btn" aria-label="Close" onclick={() => ui.close()}><X size={20} /></button>
		</div>
	</div>
{:else if ui.dialog?.kind === 'user-settings'}
	<UserSettings />
{:else if ui.dialog?.kind === 'server-settings'}
	<ServerSettings serverId={ui.dialog.serverId} />
{/if}

<svelte:window onkeydown={(e) => e.key === 'Escape' && ui.dialog?.kind === 'image' && ui.close()} />

<style>
	.sub {
		font-size: 15px;
		margin-bottom: 10px;
	}
	hr {
		border: 0;
		border-top: 1px solid var(--border);
		margin: 20px 0;
	}
	.copyrow {
		display: flex;
		gap: 6px;
	}
	.copyrow input {
		flex: 1;
		min-width: 0;
	}
	.row2 {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 12px;
	}
	.body {
		margin: 0 0 12px;
		color: var(--text-2);
		overflow-wrap: anywhere;
	}
	.kinds {
		border: 0;
		padding: 0;
		margin: 0 0 14px;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.kinds legend {
		margin-bottom: 6px;
	}
	.pick {
		list-style: none;
		margin: -6px 0 10px;
		padding: 0;
		border: 1px solid var(--border);
	}
	.pick button {
		display: flex;
		align-items: center;
		gap: 8px;
		width: 100%;
		padding: 6px 8px;
		border: 0;
		background: none;
		cursor: pointer;
		text-align: left;
	}
	.pick button:hover {
		background: var(--bg-hover);
	}
	.muted {
		color: var(--text-3);
		font-size: 14px;
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 3px 4px 3px 8px;
		border: 1px solid var(--border-strong);
		border-radius: 3px;
		background: var(--bg-2);
		font-size: 14px;
	}
	.chip button {
		border: 0;
		background: none;
		cursor: pointer;
		display: flex;
		padding: 2px;
		color: var(--text-3);
	}
	.viewer {
		position: fixed;
		inset: 0;
		z-index: 110;
		background: rgba(0, 0, 0, 0.85);
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 48px 16px 16px;
	}
	.viewer img {
		max-width: 100%;
		max-height: 100%;
		object-fit: contain;
	}
	.vbar {
		position: absolute;
		top: 8px;
		right: 8px;
		left: 16px;
		display: flex;
		justify-content: space-between;
		align-items: center;
	}
	.vbar a {
		color: #fff;
	}
	.vbar .icon-btn {
		color: #fff;
	}
	@media (max-width: 480px) {
		.row2 {
			grid-template-columns: 1fr;
			gap: 0;
		}
	}
</style>
