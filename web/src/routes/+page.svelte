<script lang="ts">
	import { goto } from '$app/navigation';
	import { onMount } from 'svelte';
	import { getToken } from '#lib/api.js';

	onMount(() => {
		goto(getToken() ? '/channels/@me' : '/login', { replaceState: true });
	});
</script>
