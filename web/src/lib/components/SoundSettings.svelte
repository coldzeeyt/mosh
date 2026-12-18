<script lang="ts">
	import { Play } from '@lucide/svelte';
	import { sounds, SOUND_LIST } from '#lib/sounds.svelte.js';
</script>

<h2>Sounds</h2>
<div class="field">
	<label for="svol">Sound volume: {sounds.s.volume}%</label>
	<input id="svol" type="range" min="0" max="100" value={sounds.s.volume} oninput={(e) => sounds.setVolume(+e.currentTarget.value)} />
</div>

<ul class="list">
	{#each SOUND_LIST as snd (snd.id)}
		<li>
			<label class="check"><input type="checkbox" checked={sounds.enabled(snd.id)} onchange={(e) => sounds.setEnabled(snd.id, e.currentTarget.checked)} /> <span>{snd.label}</span></label>
			<button class="icon-btn" title="Play {snd.label.toLowerCase()}" aria-label="Play {snd.label.toLowerCase()}" onclick={() => sounds.play(snd.id, true)}><Play size={16} /></button>
		</li>
	{/each}
</ul>

<style>
	h2 {
		font-size: 22px;
		margin-bottom: 20px;
	}
	input[type='range'] {
		width: 100%;
		max-width: 420px;
	}
	.list {
		list-style: none;
		margin: 8px 0 0;
		padding: 0;
		border-top: 1px solid var(--border);
	}
	li {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		padding: 4px 0;
		border-bottom: 1px solid var(--border);
	}
	li .check {
		margin: 0;
		min-width: 0;
	}
</style>
