<script lang="ts">
	import '../app.css';
	import { onMount } from 'svelte';
	import { store } from '#lib/store.svelte.js';
	import { getToken } from '#lib/api.js';

	let { children } = $props();

	onMount(() => {
		if (getToken()) store.connect();
	});
</script>

{@render children()}
