<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { store } from '#lib/store.svelte.js';
	import { getToken, serverUrl, setServerUrl } from '#lib/api.js';

	let mode = $state<'login' | 'register'>('login');
	let username = $state('');
	let displayName = $state('');
	let password = $state('');
	let busy = $state(false);
	let err = $state('');
	// The desktop app has no origin of its own, so it asks which server to use.
	const isDesktop = typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || location.protocol === 'tauri:');
	let server = $state(isDesktop ? (localStorage.getItem('mosh.server') ?? '') : '');

	let next = $derived(page.url.searchParams.get('next') || '/channels/@me');

	onMount(() => {
		if (getToken()) goto(next, { replaceState: true });
	});

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		err = '';
		try {
			if (isDesktop) {
				const u = server.trim();
				if (!/^https?:\/\//.test(u)) throw new Error('Server address must start with https://');
				setServerUrl(u);
			}
			if (mode === 'login') await store.login(username, password);
			else await store.register(username, password, displayName || undefined);
			goto(next.startsWith('/') ? next : '/channels/@me', { replaceState: true });
		} catch (ex) {
			err = (ex as Error).message;
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>{mode === 'login' ? 'Log in' : 'Create account'} · Mosh</title></svelte:head>

<main>
	<form class="box" onsubmit={submit}>
		<img class="logo" src="/logo-wordmark.png" alt="Mosh" width="120" height="120" />
		<h1>{mode === 'login' ? 'Log in' : 'Create an account'}</h1>
		{#if isDesktop}
			<div class="field">
				<label for="srv">Server address</label>
				<input id="srv" type="url" bind:value={server} placeholder="https://chat.example.com" required />
			</div>
		{/if}
		<div class="field">
			<label for="un">Username</label>
			<input id="un" type="text" bind:value={username} autocomplete="username" autocapitalize="none" spellcheck="false" required minlength="2" maxlength="32" />
			{#if mode === 'register'}<span class="hint">Letters, numbers, _ and . only.</span>{/if}
		</div>
		{#if mode === 'register'}
			<div class="field">
				<label for="dn">Display name <span class="opt">(optional)</span></label>
				<input id="dn" type="text" bind:value={displayName} maxlength="32" />
			</div>
		{/if}
		<div class="field">
			<label for="pw">Password</label>
			<input id="pw" type="password" bind:value={password} autocomplete={mode === 'login' ? 'current-password' : 'new-password'} required minlength={mode === 'register' ? 8 : 1} />
			{#if mode === 'register'}<span class="hint">At least 8 characters.</span>{/if}
		</div>
		{#if err}<p class="error" role="alert">{err}</p>{/if}
		<button class="btn primary wide" disabled={busy}>{mode === 'login' ? 'Log in' : 'Create account'}</button>
		<p class="switch">
			{#if mode === 'login'}
				New here? <button type="button" class="link" onclick={() => { mode = 'register'; err = ''; }}>Create an account</button>
			{:else}
				Already have an account? <button type="button" class="link" onclick={() => { mode = 'login'; err = ''; }}>Log in</button>
			{/if}
		</p>
	</form>
</main>

<style>
	main {
		min-height: 100%;
		display: flex;
		align-items: center;
		justify-content: center;
		padding: 24px 16px;
		background: var(--bg-2);
		overflow-y: auto;
		height: 100%;
	}
	.box {
		width: 100%;
		max-width: 380px;
		background: var(--bg);
		border: 1px solid var(--border-strong);
		border-radius: 4px;
		padding: 24px 24px 18px;
		margin: auto;
	}
	.logo {
		display: block;
		margin: -8px auto 4px;
		width: 120px;
		height: 120px;
	}
	:global([data-theme='dark']) .logo {
		filter: invert(1) hue-rotate(180deg);
	}
	h1 {
		font-size: 20px;
		text-align: center;
		margin-bottom: 18px;
	}
	.opt {
		font-weight: 400;
		color: var(--text-3);
	}
	.wide {
		width: 100%;
		min-height: 40px;
		font-size: 15px;
	}
	.switch {
		text-align: center;
		font-size: 14px;
		color: var(--text-2);
		margin: 14px 0 0;
	}
	.link {
		border: 0;
		background: none;
		padding: 0;
		color: var(--link);
		cursor: pointer;
		text-decoration: underline;
		font-size: 14px;
	}
</style>
